//! Port of `valhalla/mjolnir/osmnodelinguistic.h` (72 bytes on disk, `linguistic_node.bin`).

macro_rules! node_linguistic {
    ($($field:ident, $get:ident, $set:ident;)*) => {
        /// Per-node language and pronunciation string indexes.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
        #[repr(C)]
        pub struct OSMNodeLinguistic {
            $(pub $field: u32,)*
        }

        impl OSMNodeLinguistic {
            pub fn new() -> Self {
                Self::default()
            }

            $(
                pub fn $get(&self) -> u32 {
                    self.$field
                }
                pub fn $set(&mut self, idx: u32) {
                    self.$field = idx;
                }
            )*

            /// `isEmpty()`: every index is 0.
            pub fn is_empty(&self) -> bool {
                true $(&& self.$field == 0)*
            }
        }
    };
}

node_linguistic! {
    name_lang_index_, name_lang_index, set_name_lang_index;
    name_pronunciation_ipa_index_, name_pronunciation_ipa_index, set_name_pronunciation_ipa_index;
    name_pronunciation_ipa_lang_index_, name_pronunciation_ipa_lang_index,
        set_name_pronunciation_ipa_lang_index;
    name_pronunciation_nt_sampa_index_, name_pronunciation_nt_sampa_index,
        set_name_pronunciation_nt_sampa_index;
    name_pronunciation_nt_sampa_lang_index_, name_pronunciation_nt_sampa_lang_index,
        set_name_pronunciation_nt_sampa_lang_index;
    name_pronunciation_katakana_index_, name_pronunciation_katakana_index,
        set_name_pronunciation_katakana_index;
    name_pronunciation_katakana_lang_index_, name_pronunciation_katakana_lang_index,
        set_name_pronunciation_katakana_lang_index;
    name_pronunciation_jeita_index_, name_pronunciation_jeita_index,
        set_name_pronunciation_jeita_index;
    name_pronunciation_jeita_lang_index_, name_pronunciation_jeita_lang_index,
        set_name_pronunciation_jeita_lang_index;
    ref_lang_index_, ref_lang_index, set_ref_lang_index;
    ref_pronunciation_ipa_index_, ref_pronunciation_ipa_index, set_ref_pronunciation_ipa_index;
    ref_pronunciation_ipa_lang_index_, ref_pronunciation_ipa_lang_index,
        set_ref_pronunciation_ipa_lang_index;
    ref_pronunciation_nt_sampa_index_, ref_pronunciation_nt_sampa_index,
        set_ref_pronunciation_nt_sampa_index;
    ref_pronunciation_nt_sampa_lang_index_, ref_pronunciation_nt_sampa_lang_index,
        set_ref_pronunciation_nt_sampa_lang_index;
    ref_pronunciation_katakana_index_, ref_pronunciation_katakana_index,
        set_ref_pronunciation_katakana_index;
    ref_pronunciation_katakana_lang_index_, ref_pronunciation_katakana_lang_index,
        set_ref_pronunciation_katakana_lang_index;
    ref_pronunciation_jeita_index_, ref_pronunciation_jeita_index,
        set_ref_pronunciation_jeita_index;
    ref_pronunciation_jeita_lang_index_, ref_pronunciation_jeita_lang_index,
        set_ref_pronunciation_jeita_lang_index;
}

const _: () = assert!(std::mem::size_of::<OSMNodeLinguistic>() == 72);
