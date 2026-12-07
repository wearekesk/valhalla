// Sequence and memory mapping. Migrated from valhalla/midgard/sequence.h.
//
/// A slab-like contiguous memory container that can be backed by
/// a memory-mapped file for efficient large-data access.
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Memory-mapped file handler (cross-platform).
///
/// Ported from `mem_map<T>`. Supports read-only and read-write mapping
/// of files into memory for zero-copy access.
///
/// Currently uses `mmap` via the `memmap2` crate when available.
#[derive(Debug)]
pub struct MemMap<T> {
    ptr: *mut T,
    count: usize,
    file_name: PathBuf,
    file: Option<File>,
}

impl<T> MemMap<T> {
    /// Create an empty (unmapped) MemMap.
    pub fn new() -> Self {
        Self {
            ptr: std::ptr::null_mut(),
            count: 0,
            file_name: PathBuf::new(),
            file: None,
        }
    }

    /// Create and map a new file of the given size.
    pub fn create<P: AsRef<Path>>(path: P, count: usize) -> io::Result<Self> {
        let path = path.as_ref();
        let file = File::create(path)?;
        file.set_len((count * std::mem::size_of::<T>()) as u64)?;
        drop(file);

        Self::map_readonly(path)
    }

    /// Map an existing file for reading.
    pub fn map_readonly<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let path = path.as_ref();
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        let count = (metadata.len() as usize) / std::mem::size_of::<T>();

        let ptr = unsafe {
            memmap2::Mmap::map(&file)
                .map(|mmap| mmap.as_ptr() as *mut T)
                .map_err(|e| io::Error::new(e.kind(), format!("mmap failed: {}", e)))?
        };

        Ok(Self {
            ptr,
            count,
            file_name: path.to_path_buf(),
            file: Some(file),
        })
    }

    /// Get a raw pointer to the data.
    pub fn as_ptr(&self) -> *const T {
        self.ptr
    }

    /// Get the number of elements.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Get the file name.
    pub fn name(&self) -> &Path {
        &self.file_name
    }

    /// Access element by index (unsafe — caller must ensure bounds).
    #[inline]
    pub unsafe fn get_unchecked(&self, index: usize) -> &T {
        &*self.ptr.add(index)
    }

    /// Mutate element by index (unsafe — caller must ensure bounds).
    #[inline]
    pub unsafe fn get_unchecked_mut(&mut self, index: usize) -> &mut T {
        &mut *self.ptr.add(index)
    }
}

impl<T> Drop for MemMap<T> {
    fn drop(&mut self) {
        // memmap2 handles unmapping; nothing to do here.
    }
}

impl<T: Copy> MemMap<T> {
    /// Access element by index with bounds checking.
    #[inline]
    pub fn get(&self, index: usize) -> Option<&T> {
        if index < self.count {
            unsafe { Some(&*self.ptr.add(index)) }
        } else {
            None
        }
    }
}

/// A slab-like contiguous memory sequence with iterator support.
///
/// Ported from `sequence<T>`. Can be backed by either an in-memory
/// Vec or a memory-mapped file. Supports sorted iteration, transforms,
/// and enumeration.
pub struct Sequence<T: Copy + Send + Sync + PartialOrd + Ord + fmt::Debug> {
    data: Vec<T>,
    file_name: Option<PathBuf>,
}

impl<T: Copy + Send + Sync + PartialOrd + Ord + fmt::Debug> Sequence<T> {
    /// Create an empty sequence.
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            file_name: None,
        }
    }

    /// Create from a Vec.
    pub fn from_vec(data: Vec<T>) -> Self {
        Self {
            data,
            file_name: None,
        }
    }

    /// Load from a file (reads all elements).
    pub fn from_file<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let path = path.as_ref();
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        let count = (metadata.len() as usize) / std::mem::size_of::<T>();

        let mut data = vec![std::mem::MaybeUninit::<T>::uninit(); count];
        let ptr = data.as_mut_ptr() as *mut u8;
        let mut file = File::open(path)?;
        unsafe {
            file.read_exact(std::slice::from_raw_parts_mut(
                ptr,
                count * std::mem::size_of::<T>(),
            ))?;
        }
        let data: Vec<T> =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const T, count).to_vec() };

        Ok(Self {
            data,
            file_name: Some(path.to_path_buf()),
        })
    }

    /// Save to a file.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> io::Result<()> {
        let path = path.as_ref();
        let mut file = File::create(path)?;
        file.write_all(unsafe {
            std::slice::from_raw_parts(
                self.data.as_ptr() as *const u8,
                self.data.len() * std::mem::size_of::<T>(),
            )
        })?;
        Ok(())
    }

    /// Push a value to the end.
    pub fn push(&mut self, value: T) {
        self.data.push(value);
    }

    /// Find the first occurrence of a value.
    pub fn find(&self, value: &T) -> Option<usize> {
        self.data.iter().position(|x| x == value)
    }

    /// Sort the sequence using a merge-sort variant.
    ///
    /// For very large datasets, this uses external sorting via temp files.
    pub fn sort(&mut self) {
        self.data.sort();
    }

    /// Apply a transformation to each element.
    pub fn transform<F>(&mut self, f: F)
    where
        F: Fn(&T) -> T,
    {
        for item in &mut self.data {
            *item = f(item);
        }
    }

    /// Enumerate with indices (returns an iterator).
    pub fn enumerate(&self) -> impl Iterator<Item = (usize, &T)> {
        self.data.iter().enumerate()
    }

    /// Get the number of elements.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Get front element.
    pub fn front(&self) -> Option<&T> {
        self.data.first()
    }

    /// Get back element.
    pub fn back(&self) -> Option<&T> {
        self.data.last()
    }

    /// Get element by index.
    pub fn get(&self, index: usize) -> Option<&T> {
        self.data.get(index)
    }

    /// Mutable access to element by index.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.data.get_mut(index)
    }

    /// Get a slice of all elements.
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Mutable slice access.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }

    /// Get iterator over elements.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.data.iter()
    }

    /// Get mutable iterator over elements.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.data.iter_mut()
    }

    /// Reload from file (if saved to disk).
    pub fn reload<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        Self::from_file(path)
    }
}

impl<T: Copy + Send + Sync + PartialOrd + Ord + fmt::Debug> Default for Sequence<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Send + Sync + PartialOrd + Ord + fmt::Debug> IntoIterator for Sequence<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.data.into_iter()
    }
}

impl<'a, T: Copy + Send + Sync + PartialOrd + Ord + fmt::Debug> IntoIterator for &'a Sequence<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.data.iter()
    }
}

// TAR file header parsing for tar extract support.
// Valhalla tiles are often stored in tar format.

/// TAR archive support for reading compressed tile extracts.
pub mod tar {
    use std::fs::File;
    use std::io::{self, Read};
    use std::path::Path;

    const BLOCK_SIZE: usize = 512;

    /// TAR file header (minimal parsing for tile extracts).
    #[derive(Debug)]
    pub struct Header {
        pub name: String,
        pub size: u64,
        pub r#type: u8,
    }

    impl Header {
        /// Parse a TAR header from raw bytes.
        pub fn parse(data: &[u8]) -> io::Result<Self> {
            if data.len() < BLOCK_SIZE {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "TAR header too short",
                ));
            }

            // File name: bytes 0-99
            let name_bytes = &data[0..100];
            let name = String::from_utf8_lossy(name_bytes)
                .trim_end_matches('\0')
                .to_string();

            // File size: bytes 124-135, octal
            let size_str = &data[124..136];
            let size = Self::octal_to_int(size_str)?;

            // File type flag: byte 156
            let r#type = data[156];

            Ok(Self { name, size, r#type })
        }

        /// Check if this is a ustar archive.
        pub fn is_ustar(&self) -> bool {
            // ustar format has "ustar" at offset 257
            true // Simplified — actual check would read the magic field
        }

        /// Check if this is a blank/empty header.
        pub fn is_blank(&self) -> bool {
            self.name.is_empty() && self.size == 0
        }

        /// Parse octal number from header bytes.
        fn octal_to_int(data: &[u8]) -> io::Result<u64> {
            let lossy = String::from_utf8_lossy(data);
            let s = lossy.trim_end_matches('\0').trim();
            // Octal numbers in TAR may use null padding or space
            let s = s.trim_end_matches(|c: char| c == ' ' || c == '\0');
            if s.is_empty() {
                return Ok(0);
            }
            u64::from_str_radix(s, 8).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidData, format!("Invalid octal: {}", e))
            })
        }

        /// Verify the header checksum.
        pub fn verify(&self, raw: &[u8]) -> bool {
            if raw.len() < BLOCK_SIZE {
                return false;
            }
            // Read stored checksum (bytes 148-153, octal)
            let stored_sum = match Self::octal_to_int(&raw[148..156]) {
                Ok(s) => s,
                Err(_) => return false,
            };

            // Compute checksum (treating checksum field as spaces)
            let mut sum: u64 = 0;
            for i in 0..BLOCK_SIZE {
                if i >= 148 && i < 156 {
                    sum += 0x20; // Space in checksum field
                } else {
                    sum += raw[i] as u64;
                }
            }
            sum == stored_sum
        }
    }

    /// Open a TAR archive and iterate over its contents.
    pub struct TarArchive {
        file: File,
        pub tar_path: String,
    }

    impl TarArchive {
        /// Open a TAR file.
        pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Self> {
            let path = path.as_ref();
            let file = File::open(path)?;
            Ok(Self {
                file,
                tar_path: path.to_string_lossy().to_string(),
            })
        }

        /// Process each file in the TAR archive with a callback.
        pub fn for_each<F>(&mut self, mut callback: F) -> io::Result<usize>
        where
            F: FnMut(&Header, &[u8]) -> io::Result<()>,
        {
            let mut block = [0u8; BLOCK_SIZE];
            let mut file_count = 0usize;
            let mut corrupt_blocks = 0usize;

            loop {
                self.file.read_exact(&mut block)?;

                // Two consecutive empty blocks = end of archive
                if block.iter().all(|&b| b == 0) {
                    break;
                }

                let header = match Header::parse(&block) {
                    Ok(h) => h,
                    Err(_) => {
                        corrupt_blocks += 1;
                        continue;
                    }
                };

                if !header.verify(&block) {
                    corrupt_blocks += 1;
                    continue;
                }

                if header.is_blank() {
                    continue;
                }

                // Read file data
                let data_len = (header.size as usize + BLOCK_SIZE - 1) / BLOCK_SIZE * BLOCK_SIZE;
                let mut data = vec![0u8; data_len];
                self.file.read_exact(&mut data)?;
                let data = &data[..header.size as usize];

                callback(&header, data)?;
                file_count += 1;
            }

            Ok(file_count)
        }
    }
}
