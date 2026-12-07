//! Vendored copy of `midgard::sequence` (port of `valhalla/midgard/sequence.h`); replace with a re-export once the midgard rewrite is merged.
//! (The `tar` reader from that header lives in the tile-store crate.)

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::marker::PhantomData;
use std::ops::{Add, AddAssign, Sub, SubAssign};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

use bytemuck::Pod;
use memmap2::{Advice, Mmap, MmapMut, MmapOptions};

use crate::error::MjolnirError as MidgardError;

/// `posix_madvise` hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MemAdvice {
    #[default]
    Normal,
    Random,
    Sequential,
    WillNeed,
}

impl MemAdvice {
    fn to_memmap(self) -> Advice {
        match self {
            MemAdvice::Normal => Advice::Normal,
            MemAdvice::Random => Advice::Random,
            MemAdvice::Sequential => Advice::Sequential,
            MemAdvice::WillNeed => Advice::WillNeed,
        }
    }
}

fn os_error(name: &str, what: &str, e: &std::io::Error) -> MidgardError {
    MidgardError::Runtime(format!("{name}({what}): {e}"))
}

#[derive(Debug)]
enum Mapping {
    ReadOnly(Mmap),
    ReadWrite(MmapMut),
}

/// A file memory mapped as `count` values of `T`.
#[derive(Debug)]
pub struct MemMap<T: Pod> {
    map: Option<Mapping>,
    count: usize,
    file_name: String,
    _t: PhantomData<T>,
}

impl<T: Pod> Default for MemMap<T> {
    fn default() -> Self {
        Self {
            map: None,
            count: 0,
            file_name: String::new(),
            _t: PhantomData,
        }
    }
}

impl<T: Pod> MemMap<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Map an existing file.
    pub fn open(
        file_name: &str,
        size: usize,
        advice: MemAdvice,
        readonly: bool,
    ) -> Result<Self, MidgardError> {
        let mut m = Self::default();
        m.map(file_name, size, advice, readonly)?;
        Ok(m)
    }

    /// Create (or resize) the file to hold `new_count` values and map it.
    pub fn create(
        &mut self,
        new_file_name: &str,
        new_count: usize,
        advice: MemAdvice,
    ) -> Result<(), MidgardError> {
        let target_size = (new_count * size_of::<T>()) as u64;
        let matches = std::fs::metadata(new_file_name).is_ok_and(|m| m.len() == target_size);
        if !matches {
            let f = File::create(new_file_name).map_err(|e| os_error(new_file_name, "open", &e))?;
            f.set_len(target_size)
                .map_err(|e| os_error(new_file_name, "open", &e))?;
        }
        self.map(new_file_name, new_count, advice, false)
    }

    /// Map another file or size; a count of zero maps nothing.
    pub fn map(
        &mut self,
        new_file_name: &str,
        new_count: usize,
        advice: MemAdvice,
        readonly: bool,
    ) -> Result<(), MidgardError> {
        self.unmap();
        if new_count == 0 {
            return Ok(());
        }
        let file = OpenOptions::new()
            .read(true)
            .write(!readonly)
            .open(new_file_name)
            .map_err(|e| os_error(new_file_name, "open", &e))?;
        let len = new_count * size_of::<T>();
        let mapping = if readonly {
            // SAFETY: the file is opened by this process; concurrent external truncation is
            // undefined behaviour exactly as for the C++ mmap
            let m = unsafe { MmapOptions::new().len(len).map(&file) }
                .map_err(|e| os_error(new_file_name, "mmap", &e))?;
            let _ = m.advise(advice.to_memmap());
            Mapping::ReadOnly(m)
        } else {
            // SAFETY: as above
            let m = unsafe { MmapOptions::new().len(len).map_mut(&file) }
                .map_err(|e| os_error(new_file_name, "mmap", &e))?;
            let _ = m.advise(advice.to_memmap());
            Mapping::ReadWrite(m)
        };
        self.map = Some(mapping);
        self.count = new_count;
        self.file_name = new_file_name.to_string();
        Ok(())
    }

    pub fn map_readonly(
        &mut self,
        new_file_name: &str,
        new_count: usize,
        advice: MemAdvice,
    ) -> Result<(), MidgardError> {
        self.map(new_file_name, new_count, advice, true)
    }

    pub fn unmap(&mut self) {
        if self.map.take().is_some() {
            self.count = 0;
            self.file_name.clear();
        }
    }

    pub fn is_mapped(&self) -> bool {
        self.map.is_some()
    }

    pub fn size(&self) -> usize {
        self.count
    }

    pub fn name(&self) -> &str {
        &self.file_name
    }

    pub fn as_slice(&self) -> &[T] {
        match &self.map {
            None => &[],
            Some(Mapping::ReadOnly(m)) => bytemuck::cast_slice(&m[..]),
            Some(Mapping::ReadWrite(m)) => bytemuck::cast_slice(&m[..]),
        }
    }

    /// # Panics
    /// When the mapping is read only.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        match &mut self.map {
            None => &mut [],
            Some(Mapping::ReadOnly(_)) => panic!("{}: mapping is read only", self.file_name),
            Some(Mapping::ReadWrite(m)) => bytemuck::cast_slice_mut(&mut m[..]),
        }
    }
}

/// Position within a [`Sequence`] (the C++ `sequence::iterator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SequenceIterator {
    index: usize,
}

impl SequenceIterator {
    pub fn position(&self) -> usize {
        self.index
    }
    pub fn inc(&mut self) -> &mut Self {
        self.index = self.index.wrapping_add(1);
        self
    }
    pub fn dec(&mut self) -> &mut Self {
        self.index = self.index.wrapping_sub(1);
        self
    }
}

impl Add<usize> for SequenceIterator {
    type Output = Self;
    fn add(self, offset: usize) -> Self {
        Self {
            index: self.index.wrapping_add(offset),
        }
    }
}

impl Sub<usize> for SequenceIterator {
    type Output = Self;
    fn sub(self, offset: usize) -> Self {
        Self {
            index: self.index.wrapping_sub(offset),
        }
    }
}

impl AddAssign<usize> for SequenceIterator {
    fn add_assign(&mut self, offset: usize) {
        self.index = self.index.wrapping_add(offset);
    }
}

impl SubAssign<usize> for SequenceIterator {
    fn sub_assign(&mut self, offset: usize) {
        self.index = self.index.wrapping_sub(offset);
    }
}

/// A file backed vector of plain old data: appends go through a write buffer and
/// reads/writes through a memory map of the file.
pub struct Sequence<T: Pod> {
    file: Option<File>,
    file_name: String,
    write_buffer: Vec<T>,
    write_buffer_capacity: usize,
    memmap: MemMap<T>,
}

fn to_ordering<T>(pred: &impl Fn(&T, &T) -> bool, a: &T, b: &T) -> std::cmp::Ordering {
    if pred(a, b) {
        std::cmp::Ordering::Less
    } else if pred(b, a) {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

impl<T: Pod + Send + Sync> Sequence<T> {
    pub const NPOS: usize = usize::MAX;

    /// `1024 * 1024 * 32 / sizeof(T)`, the C++ default write buffer size.
    pub fn default_write_buffer_size() -> usize {
        1024 * 1024 * 32 / size_of::<T>()
    }

    /// `1024 * 1024 * 512 / sizeof(T)`, the C++ default sort buffer size.
    pub fn default_sort_buffer_size() -> usize {
        1024 * 1024 * 512 / size_of::<T>()
    }

    /// Open (or with `create`, truncate) the file. `write_buffer_size` is in elements.
    pub fn new(
        file_name: &str,
        create: bool,
        write_buffer_size: usize,
    ) -> Result<Self, MidgardError> {
        let seq_err =
            |e: std::io::Error| MidgardError::Runtime(format!("sequence: {file_name}: {e}"));
        let file = if create {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(file_name)
        } else {
            OpenOptions::new().read(true).write(true).open(file_name)
        }
        .map_err(seq_err)?;
        let end = file.metadata().map_err(seq_err)?.len() as usize;
        let element_count = end / size_of::<T>();
        if end != element_count * size_of::<T>() {
            return Err(MidgardError::Runtime(format!(
                "sequence: {file_name} has an incorrect size for type"
            )));
        }
        let cap = write_buffer_size.max(1);
        let mut memmap = MemMap::new();
        memmap.map(file_name, element_count, MemAdvice::Normal, false)?;
        Ok(Self {
            file: Some(file),
            file_name: file_name.to_string(),
            write_buffer: Vec::with_capacity(cap),
            write_buffer_capacity: cap,
            memmap,
        })
    }

    /// Open with the default write buffer size.
    pub fn open(file_name: &str, create: bool) -> Result<Self, MidgardError> {
        Self::new(file_name, create, Self::default_write_buffer_size())
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    pub fn push_back(&mut self, obj: T) -> Result<(), MidgardError> {
        self.write_buffer.push(obj);
        if self.write_buffer.len() == self.write_buffer_capacity {
            self.flush()?;
        }
        Ok(())
    }

    /// Linear scan for the first element where `predicate(target, candidate)` holds.
    pub fn find_first_of(
        &mut self,
        target: &T,
        predicate: impl Fn(&T, &T) -> bool,
        start_index: usize,
    ) -> Result<usize, MidgardError> {
        self.flush()?;
        let data = self.memmap.as_slice();
        Ok(data
            .iter()
            .enumerate()
            .skip(start_index)
            .find(|(_, c)| predicate(target, c))
            .map_or(Self::NPOS, |(i, _)| i))
    }

    /// Sort with the `less` predicate; large files are sorted in `buffer_size` element
    /// chunks on up to `concurrency` (max 8) threads then merged ("Parallel Sorting by
    /// Regular Sampling", Shi & Schaeffer 1992). C++ default buffer size is
    /// `1024 * 1024 * 512 / sizeof(T)`.
    pub fn sort<P>(
        &mut self,
        predicate: P,
        concurrency: usize,
        buffer_size: usize,
    ) -> Result<(), MidgardError>
    where
        P: Fn(&T, &T) -> bool + Sync,
    {
        self.flush()?;
        let n = self.memmap.size();
        if n == 0 {
            return Ok(());
        }
        let buffer_size = buffer_size.max(1);

        if buffer_size >= n + self.write_buffer.len() {
            self.memmap
                .as_mut_slice()
                .sort_unstable_by(|a, b| to_ordering(&predicate, a, b));
            return Ok(());
        }

        // no more threads than chunks so every worker handles at least ~buffer_size elements
        let chunk_count = 1 + (n - 1) / buffer_size;
        // more than 8 gives little while hitting old disks hard
        let concurrency = concurrency.clamp(1, 8).min(chunk_count);

        {
            let chunks: Vec<Mutex<&mut [T]>> = self
                .memmap
                .as_mut_slice()
                .chunks_mut(buffer_size)
                .map(Mutex::new)
                .collect();
            let next_chunk = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..concurrency {
                    scope.spawn(|| {
                        loop {
                            let chunk = next_chunk.fetch_add(1, AtomicOrdering::Relaxed);
                            if chunk >= chunk_count {
                                break;
                            }
                            let mut guard = chunks[chunk]
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            guard.sort_unstable_by(|a, b| to_ordering(&predicate, a, b));
                        }
                    });
                }
            });
        }

        let tmp_path = tmp_path_for(&self.file_name);
        {
            let data = self.memmap.as_slice();
            let partition_count = concurrency;

            // splitters are quantiles of pooled per-chunk samples
            let mut samples = Vec::with_capacity(chunk_count * (partition_count - 1));
            for chunk in 0..chunk_count {
                let begin = chunk * buffer_size;
                let len = n.min(begin + buffer_size) - begin;
                for k in 1..partition_count {
                    samples.push(data[begin + k * len / partition_count]);
                }
            }
            samples.sort_unstable_by(|a, b| to_ordering(&predicate, a, b));

            let mut boundaries: Vec<Vec<usize>> = Vec::with_capacity(chunk_count);
            for chunk in 0..chunk_count {
                let end = n.min(chunk * buffer_size + buffer_size);
                let mut bounds = Vec::with_capacity(partition_count + 1);
                bounds.push(chunk * buffer_size);
                for k in 1..partition_count {
                    let splitter = &samples[k * samples.len() / partition_count];
                    let from = *bounds.last().expect("non-empty");
                    // searching from the previous boundary keeps bounds monotonic
                    let idx = from + data[from..end].partition_point(|x| predicate(x, splitter));
                    bounds.push(idx);
                }
                bounds.push(end);
                boundaries.push(bounds);
            }

            let mut output_offsets = vec![0usize; partition_count];
            for k in 1..partition_count {
                output_offsets[k] = output_offsets[k - 1];
                for b in &boundaries {
                    output_offsets[k] += b[k] - b[k - 1];
                }
            }

            let tmp_str = tmp_path.to_string_lossy().to_string();
            let _ = std::fs::remove_file(&tmp_path);
            let mut output = MemMap::<T>::new();
            output.create(&tmp_str, n, MemAdvice::Normal)?;

            // partitions are disjoint by value so each merges into its own output range
            let mut outs: Vec<&mut [T]> = Vec::with_capacity(partition_count);
            let mut rest = output.as_mut_slice();
            for k in 0..partition_count {
                let len = if k + 1 < partition_count {
                    output_offsets[k + 1] - output_offsets[k]
                } else {
                    n - output_offsets[k]
                };
                let (head, tail) = rest.split_at_mut(len);
                outs.push(head);
                rest = tail;
            }

            std::thread::scope(|scope| {
                for (k, out) in outs.into_iter().enumerate() {
                    let boundaries = &boundaries;
                    let predicate = &predicate;
                    scope.spawn(move || merge_partition(data, boundaries, k, out, predicate));
                }
            });
        }

        self.file = None;
        self.memmap.unmap();
        let _ = std::fs::remove_file(&self.file_name);
        std::fs::rename(&tmp_path, &self.file_name)
            .map_err(|e| MidgardError::Runtime(format!("sequence: {}: {e}", self.file_name)))?;

        let mut reloaded = Sequence::<T>::new(&self.file_name, false, self.write_buffer_capacity)?;
        self.file = reloaded.file.take();
        self.memmap = std::mem::take(&mut reloaded.memmap);
        Ok(())
    }

    /// Apply `predicate` to every element in place.
    pub fn transform(&mut self, mut predicate: impl FnMut(&mut T)) -> Result<(), MidgardError> {
        self.flush()?;
        for item in self.memmap.as_mut_slice() {
            let mut v = *item;
            predicate(&mut v);
            *item = v;
        }
        Ok(())
    }

    /// Visit every element.
    pub fn enumerate(&mut self, mut predicate: impl FnMut(&T)) -> Result<(), MidgardError> {
        self.flush()?;
        for item in self.memmap.as_slice() {
            predicate(item);
        }
        Ok(())
    }

    /// Write the buffered elements to the file and remap it.
    pub fn flush(&mut self) -> Result<(), MidgardError> {
        if self.write_buffer.is_empty() {
            return Ok(());
        }
        let err =
            |e: std::io::Error| MidgardError::Runtime(format!("sequence: {}: {e}", self.file_name));
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| MidgardError::Runtime("sequence: file closed".into()))?;
        file.seek(SeekFrom::End(0)).map_err(err)?;
        file.write_all(bytemuck::cast_slice(&self.write_buffer))
            .map_err(err)?;
        file.flush().map_err(err)?;
        let new_count = self.memmap.size() + self.write_buffer.len();
        let name = self.file_name.clone();
        self.memmap
            .map(&name, new_count, MemAdvice::Normal, false)?;
        self.write_buffer.clear();
        Ok(())
    }

    /// Elements written so far (mapped plus buffered).
    pub fn size(&self) -> usize {
        self.memmap.size() + self.write_buffer.len()
    }

    /// Binary search of a file written in sorted order; `end()` when not found.
    pub fn find(
        &mut self,
        target: &T,
        predicate: impl Fn(&T, &T) -> bool,
    ) -> Result<SequenceIterator, MidgardError> {
        self.flush()?;
        let data = self.memmap.as_slice();
        if data.is_empty() {
            return Ok(self.end());
        }
        let found = data.partition_point(|x| predicate(x, target));
        if found == data.len() {
            return Ok(self.end());
        }
        if !(predicate(target, &data[found]) || predicate(&data[found], target)) {
            return Ok(self.at(found));
        }
        Ok(self.end())
    }

    pub fn at(&self, index: usize) -> SequenceIterator {
        SequenceIterator { index }
    }

    /// Read an element (from the map, or the write buffer past its end).
    ///
    /// # Panics
    /// When the index is out of range (C++ `std::vector::at` throws).
    pub fn get(&self, index: usize) -> T {
        let mapped = self.memmap.size();
        if index >= mapped {
            self.write_buffer[index - mapped]
        } else {
            self.memmap.as_slice()[index]
        }
    }

    pub fn get_at(&self, it: SequenceIterator) -> T {
        self.get(it.index)
    }

    /// Overwrite an element (in the map, or the write buffer past its end).
    pub fn set(&mut self, index: usize, value: T) {
        let mapped = self.memmap.size();
        if index >= mapped {
            self.write_buffer[index - mapped] = value;
        } else {
            self.memmap.as_mut_slice()[index] = value;
        }
    }

    pub fn set_at(&mut self, it: SequenceIterator, value: T) {
        self.set(it.index, value);
    }

    pub fn front(&self) -> T {
        self.get(0)
    }

    pub fn back(&mut self) -> Result<T, MidgardError> {
        self.flush()?;
        Ok(self.get(self.memmap.size().wrapping_sub(1)))
    }

    pub fn begin(&self) -> SequenceIterator {
        self.at(0)
    }

    pub fn end(&self) -> SequenceIterator {
        SequenceIterator {
            index: self.memmap.size() + self.write_buffer.len(),
        }
    }

    /// Iterate over every element by value.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        (0..self.size()).map(move |i| self.get(i))
    }
}

impl<T: Pod> Drop for Sequence<T> {
    fn drop(&mut self) {
        if self.write_buffer.is_empty() {
            return;
        }
        if let Some(file) = self.file.as_mut() {
            let _ = file.seek(SeekFrom::End(0));
            let _ = file.write_all(bytemuck::cast_slice(&self.write_buffer));
            let _ = file.flush();
        }
        self.write_buffer.clear();
    }
}

fn tmp_path_for(file_name: &str) -> PathBuf {
    let p = Path::new(file_name);
    let name = p
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().to_string());
    p.with_file_name(format!("{name}.tmp"))
}

fn merge_partition<T: Pod, P: Fn(&T, &T) -> bool>(
    data: &[T],
    boundaries: &[Vec<usize>],
    k: usize,
    out: &mut [T],
    predicate: &P,
) {
    let chunk_count = boundaries.len();
    let mut cursors = vec![0usize; chunk_count];
    // min-heap of chunk indexes ordered by each chunk's current front element
    let mut heap: Vec<usize> = Vec::with_capacity(chunk_count);
    for chunk in 0..chunk_count {
        cursors[chunk] = boundaries[chunk][k];
        if cursors[chunk] < boundaries[chunk][k + 1] {
            heap.push(chunk);
        }
    }
    let less =
        |a: usize, b: usize, cursors: &[usize]| predicate(&data[cursors[a]], &data[cursors[b]]);
    let sift_down = |heap: &mut Vec<usize>, cursors: &[usize], mut i: usize| {
        let n = heap.len();
        loop {
            let l = 2 * i + 1;
            if l >= n {
                break;
            }
            let r = l + 1;
            let mut m = l;
            if r < n && less(heap[r], heap[l], cursors) {
                m = r;
            }
            if less(heap[m], heap[i], cursors) {
                heap.swap(m, i);
                i = m;
            } else {
                break;
            }
        }
    };
    for i in (0..heap.len() / 2).rev() {
        sift_down(&mut heap, &cursors, i);
    }
    let mut out_idx = 0;
    while let Some(&chunk) = heap.first() {
        out[out_idx] = data[cursors[chunk]];
        out_idx += 1;
        cursors[chunk] += 1;
        if cursors[chunk] >= boundaries[chunk][k + 1] {
            let last = heap.len() - 1;
            heap.swap(0, last);
            heap.pop();
        }
        if !heap.is_empty() {
            sift_down(&mut heap, &cursors, 0);
        }
    }
}
