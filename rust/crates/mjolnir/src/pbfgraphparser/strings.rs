//! The per-object string scratch state of the C++ `graph_parser` (its `std::string` members).

/// Every `std::string` member of the C++ `graph_parser`, named without the trailing underscore.
#[derive(Debug, Default, Clone)]
pub(super) struct ParserStrings {
    pub(super) r#ref: String,
    pub(super) ref_language: String,
    pub(super) ref_w_lang: String,
    pub(super) ref_left: String,
    pub(super) ref_right: String,
    pub(super) ref_lang_left: String,
    pub(super) ref_lang_right: String,
    pub(super) ref_left_w_lang: String,
    pub(super) ref_right_w_lang: String,
    pub(super) int_ref: String,
    pub(super) int_ref_language: String,
    pub(super) int_ref_w_lang: String,
    pub(super) int_ref_left: String,
    pub(super) int_ref_right: String,
    pub(super) int_ref_lang_left: String,
    pub(super) int_ref_lang_right: String,
    pub(super) int_ref_left_w_lang: String,
    pub(super) int_ref_right_w_lang: String,
    pub(super) direction: String,
    pub(super) int_direction: String,
    pub(super) direction_pronunciation: String,
    pub(super) int_direction_pronunciation: String,
    pub(super) direction_pronunciation_nt_sampa: String,
    pub(super) int_direction_pronunciation_nt_sampa: String,
    pub(super) direction_pronunciation_katakana: String,
    pub(super) int_direction_pronunciation_katakana: String,
    pub(super) direction_pronunciation_jeita: String,
    pub(super) int_direction_pronunciation_jeita: String,
    pub(super) name: String,
    pub(super) language: String,
    pub(super) name_w_lang: String,
    pub(super) service: String,
    pub(super) amenity: String,
    pub(super) ref_ipa: String,
    pub(super) ref_left_ipa: String,
    pub(super) ref_right_ipa: String,
    pub(super) ref_katakana: String,
    pub(super) ref_left_katakana: String,
    pub(super) ref_right_katakana: String,
    pub(super) ref_jeita: String,
    pub(super) ref_left_jeita: String,
    pub(super) ref_right_jeita: String,
    pub(super) ref_nt_sampa: String,
    pub(super) ref_left_nt_sampa: String,
    pub(super) ref_right_nt_sampa: String,
    pub(super) int_ref_ipa: String,
    pub(super) int_ref_left_ipa: String,
    pub(super) int_ref_right_ipa: String,
    pub(super) int_ref_katakana: String,
    pub(super) int_ref_left_katakana: String,
    pub(super) int_ref_right_katakana: String,
    pub(super) int_ref_jeita: String,
    pub(super) int_ref_left_jeita: String,
    pub(super) int_ref_right_jeita: String,
    pub(super) int_ref_nt_sampa: String,
    pub(super) int_ref_left_nt_sampa: String,
    pub(super) int_ref_right_nt_sampa: String,
    pub(super) name_ipa: String,
    pub(super) name_left_ipa: String,
    pub(super) name_right_ipa: String,
    pub(super) name_forward_ipa: String,
    pub(super) name_backward_ipa: String,
    pub(super) name_katakana: String,
    pub(super) name_left_katakana: String,
    pub(super) name_right_katakana: String,
    pub(super) name_forward_katakana: String,
    pub(super) name_backward_katakana: String,
    pub(super) name_jeita: String,
    pub(super) name_left_jeita: String,
    pub(super) name_right_jeita: String,
    pub(super) name_forward_jeita: String,
    pub(super) name_backward_jeita: String,
    pub(super) name_nt_sampa: String,
    pub(super) name_left_nt_sampa: String,
    pub(super) name_right_nt_sampa: String,
    pub(super) name_forward_nt_sampa: String,
    pub(super) name_backward_nt_sampa: String,
    pub(super) alt_name_ipa: String,
    pub(super) alt_name_left_ipa: String,
    pub(super) alt_name_right_ipa: String,
    pub(super) alt_name_katakana: String,
    pub(super) alt_name_left_katakana: String,
    pub(super) alt_name_right_katakana: String,
    pub(super) alt_name_jeita: String,
    pub(super) alt_name_left_jeita: String,
    pub(super) alt_name_right_jeita: String,
    pub(super) alt_name_nt_sampa: String,
    pub(super) alt_name_left_nt_sampa: String,
    pub(super) alt_name_right_nt_sampa: String,
    pub(super) official_name_ipa: String,
    pub(super) official_name_left_ipa: String,
    pub(super) official_name_right_ipa: String,
    pub(super) official_name_katakana: String,
    pub(super) official_name_left_katakana: String,
    pub(super) official_name_right_katakana: String,
    pub(super) official_name_jeita: String,
    pub(super) official_name_left_jeita: String,
    pub(super) official_name_right_jeita: String,
    pub(super) official_name_nt_sampa: String,
    pub(super) official_name_left_nt_sampa: String,
    pub(super) official_name_right_nt_sampa: String,
    pub(super) tunnel_name_ipa: String,
    pub(super) tunnel_name_left_ipa: String,
    pub(super) tunnel_name_right_ipa: String,
    pub(super) tunnel_name_katakana: String,
    pub(super) tunnel_name_left_katakana: String,
    pub(super) tunnel_name_right_katakana: String,
    pub(super) tunnel_name_jeita: String,
    pub(super) tunnel_name_left_jeita: String,
    pub(super) tunnel_name_right_jeita: String,
    pub(super) tunnel_name_nt_sampa: String,
    pub(super) tunnel_name_left_nt_sampa: String,
    pub(super) tunnel_name_right_nt_sampa: String,
    pub(super) destination_ipa: String,
    pub(super) destination_forward_ipa: String,
    pub(super) destination_backward_ipa: String,
    pub(super) destination_katakana: String,
    pub(super) destination_forward_katakana: String,
    pub(super) destination_backward_katakana: String,
    pub(super) destination_jeita: String,
    pub(super) destination_forward_jeita: String,
    pub(super) destination_backward_jeita: String,
    pub(super) destination_nt_sampa: String,
    pub(super) destination_forward_nt_sampa: String,
    pub(super) destination_backward_nt_sampa: String,
    pub(super) destination_ref_ipa: String,
    pub(super) destination_ref_to_ipa: String,
    pub(super) destination_street_ipa: String,
    pub(super) destination_street_to_ipa: String,
    pub(super) junction_ref_ipa: String,
    pub(super) junction_name_ipa: String,
    pub(super) destination_ref_nt_sampa: String,
    pub(super) destination_ref_to_nt_sampa: String,
    pub(super) destination_street_nt_sampa: String,
    pub(super) destination_street_to_nt_sampa: String,
    pub(super) junction_ref_nt_sampa: String,
    pub(super) junction_name_nt_sampa: String,
    pub(super) destination_ref_katakana: String,
    pub(super) destination_ref_to_katakana: String,
    pub(super) destination_street_katakana: String,
    pub(super) destination_street_to_katakana: String,
    pub(super) junction_ref_katakana: String,
    pub(super) junction_name_katakana: String,
    pub(super) destination_ref_jeita: String,
    pub(super) destination_ref_to_jeita: String,
    pub(super) destination_street_jeita: String,
    pub(super) destination_street_to_jeita: String,
    pub(super) junction_ref_jeita: String,
    pub(super) junction_name_jeita: String,
    pub(super) name_left: String,
    pub(super) name_right: String,
    pub(super) lang_left: String,
    pub(super) lang_right: String,
    pub(super) name_left_w_lang: String,
    pub(super) name_right_w_lang: String,
    pub(super) name_forward: String,
    pub(super) name_backward: String,
    pub(super) lang_forward: String,
    pub(super) lang_backward: String,
    pub(super) name_forward_w_lang: String,
    pub(super) name_backward_w_lang: String,
    pub(super) official_name: String,
    pub(super) official_language: String,
    pub(super) official_name_w_lang: String,
    pub(super) official_name_left: String,
    pub(super) official_name_right: String,
    pub(super) official_lang_left: String,
    pub(super) official_lang_right: String,
    pub(super) official_name_left_w_lang: String,
    pub(super) official_name_right_w_lang: String,
    pub(super) tunnel_name: String,
    pub(super) tunnel_language: String,
    pub(super) tunnel_name_w_lang: String,
    pub(super) tunnel_name_left: String,
    pub(super) tunnel_name_right: String,
    pub(super) tunnel_lang_left: String,
    pub(super) tunnel_lang_right: String,
    pub(super) tunnel_name_left_w_lang: String,
    pub(super) tunnel_name_right_w_lang: String,
    pub(super) alt_name: String,
    pub(super) alt_language: String,
    pub(super) alt_name_w_lang: String,
    pub(super) alt_name_left: String,
    pub(super) alt_name_right: String,
    pub(super) alt_lang_left: String,
    pub(super) alt_lang_right: String,
    pub(super) alt_name_left_w_lang: String,
    pub(super) alt_name_right_w_lang: String,
    pub(super) destination: String,
    pub(super) destination_language: String,
    pub(super) destination_w_lang: String,
    pub(super) destination_forward: String,
    pub(super) destination_forward_language: String,
    pub(super) destination_forward_w_lang: String,
    pub(super) destination_backward: String,
    pub(super) destination_backward_language: String,
    pub(super) destination_backward_w_lang: String,
    pub(super) destination_ref: String,
    pub(super) destination_ref_language: String,
    pub(super) destination_ref_w_lang: String,
    pub(super) destination_ref_to: String,
    pub(super) destination_ref_to_language: String,
    pub(super) destination_ref_to_w_lang: String,
    pub(super) destination_street: String,
    pub(super) destination_street_language: String,
    pub(super) destination_street_w_lang: String,
    pub(super) destination_street_to: String,
    pub(super) destination_street_to_language: String,
    pub(super) destination_street_to_w_lang: String,
    pub(super) junction_name: String,
    pub(super) junction_name_language: String,
    pub(super) junction_name_w_lang: String,
    pub(super) junction_ref: String,
    pub(super) junction_ref_language: String,
    pub(super) junction_ref_w_lang: String,
}

impl ParserStrings {
    /// The strings `graph_parser::way` clears before processing a way. The katakana, jeita and
    /// nt-sampa direction pronunciations are not in the C++ list, so they carry over between ways.
    pub(super) fn reset_for_way(&mut self) {
        self.name.clear();
        self.language.clear();
        self.name_w_lang.clear();
        self.service.clear();
        self.amenity.clear();
        self.name_left.clear();
        self.name_right.clear();
        self.lang_left.clear();
        self.lang_right.clear();
        self.name_left_w_lang.clear();
        self.name_right_w_lang.clear();
        self.name_forward.clear();
        self.name_backward.clear();
        self.lang_forward.clear();
        self.lang_backward.clear();
        self.name_forward_w_lang.clear();
        self.name_backward_w_lang.clear();
        self.ref_ipa.clear();
        self.ref_left_ipa.clear();
        self.ref_right_ipa.clear();
        self.ref_katakana.clear();
        self.ref_left_katakana.clear();
        self.ref_right_katakana.clear();
        self.ref_jeita.clear();
        self.ref_left_jeita.clear();
        self.ref_right_jeita.clear();
        self.ref_nt_sampa.clear();
        self.ref_left_nt_sampa.clear();
        self.ref_right_nt_sampa.clear();
        self.int_ref_ipa.clear();
        self.int_ref_left_ipa.clear();
        self.int_ref_right_ipa.clear();
        self.int_ref_katakana.clear();
        self.int_ref_left_katakana.clear();
        self.int_ref_right_katakana.clear();
        self.int_ref_jeita.clear();
        self.int_ref_left_jeita.clear();
        self.int_ref_right_jeita.clear();
        self.int_ref_nt_sampa.clear();
        self.int_ref_left_nt_sampa.clear();
        self.int_ref_right_nt_sampa.clear();
        self.name_ipa.clear();
        self.name_left_ipa.clear();
        self.name_right_ipa.clear();
        self.name_forward_ipa.clear();
        self.name_backward_ipa.clear();
        self.name_katakana.clear();
        self.name_left_katakana.clear();
        self.name_right_katakana.clear();
        self.name_forward_katakana.clear();
        self.name_backward_katakana.clear();
        self.name_jeita.clear();
        self.name_left_jeita.clear();
        self.name_right_jeita.clear();
        self.name_forward_jeita.clear();
        self.name_backward_jeita.clear();
        self.name_nt_sampa.clear();
        self.name_left_nt_sampa.clear();
        self.name_right_nt_sampa.clear();
        self.name_forward_nt_sampa.clear();
        self.name_backward_nt_sampa.clear();
        self.alt_name_ipa.clear();
        self.alt_name_left_ipa.clear();
        self.alt_name_right_ipa.clear();
        self.alt_name_katakana.clear();
        self.alt_name_left_katakana.clear();
        self.alt_name_right_katakana.clear();
        self.alt_name_jeita.clear();
        self.alt_name_left_jeita.clear();
        self.alt_name_right_jeita.clear();
        self.alt_name_nt_sampa.clear();
        self.alt_name_left_nt_sampa.clear();
        self.alt_name_right_nt_sampa.clear();
        self.official_name_ipa.clear();
        self.official_name_left_ipa.clear();
        self.official_name_right_ipa.clear();
        self.official_name_katakana.clear();
        self.official_name_left_katakana.clear();
        self.official_name_right_katakana.clear();
        self.official_name_jeita.clear();
        self.official_name_left_jeita.clear();
        self.official_name_right_jeita.clear();
        self.official_name_nt_sampa.clear();
        self.official_name_left_nt_sampa.clear();
        self.official_name_right_nt_sampa.clear();
        self.tunnel_name_ipa.clear();
        self.tunnel_name_left_ipa.clear();
        self.tunnel_name_right_ipa.clear();
        self.tunnel_name_katakana.clear();
        self.tunnel_name_left_katakana.clear();
        self.tunnel_name_right_katakana.clear();
        self.tunnel_name_jeita.clear();
        self.tunnel_name_left_jeita.clear();
        self.tunnel_name_right_jeita.clear();
        self.tunnel_name_nt_sampa.clear();
        self.tunnel_name_left_nt_sampa.clear();
        self.tunnel_name_right_nt_sampa.clear();
        self.official_name.clear();
        self.official_language.clear();
        self.official_name_w_lang.clear();
        self.official_name_left.clear();
        self.official_name_right.clear();
        self.official_lang_left.clear();
        self.official_lang_right.clear();
        self.official_name_left_w_lang.clear();
        self.official_name_right_w_lang.clear();
        self.tunnel_name.clear();
        self.tunnel_language.clear();
        self.tunnel_name_w_lang.clear();
        self.tunnel_name_left.clear();
        self.tunnel_name_right.clear();
        self.tunnel_lang_left.clear();
        self.tunnel_lang_right.clear();
        self.tunnel_name_left_w_lang.clear();
        self.tunnel_name_right_w_lang.clear();
        self.alt_name.clear();
        self.alt_language.clear();
        self.alt_name_w_lang.clear();
        self.alt_name_left.clear();
        self.alt_name_right.clear();
        self.alt_lang_left.clear();
        self.alt_lang_right.clear();
        self.alt_name_left_w_lang.clear();
        self.alt_name_right_w_lang.clear();
        self.destination.clear();
        self.destination_language.clear();
        self.destination_w_lang.clear();
        self.destination_forward.clear();
        self.destination_forward_language.clear();
        self.destination_forward_w_lang.clear();
        self.destination_backward.clear();
        self.destination_backward_language.clear();
        self.destination_backward_w_lang.clear();
        self.destination_ref.clear();
        self.destination_ref_language.clear();
        self.destination_ref_w_lang.clear();
        self.destination_ref_to.clear();
        self.destination_ref_to_language.clear();
        self.destination_ref_to_w_lang.clear();
        self.destination_street.clear();
        self.destination_street_language.clear();
        self.destination_street_w_lang.clear();
        self.destination_street_to.clear();
        self.destination_street_to_language.clear();
        self.destination_street_to_w_lang.clear();
        self.junction_ref.clear();
        self.junction_ref_language.clear();
        self.junction_ref_w_lang.clear();
        self.junction_name.clear();
        self.junction_name_language.clear();
        self.junction_name_w_lang.clear();
        self.destination_ipa.clear();
        self.destination_forward_ipa.clear();
        self.destination_backward_ipa.clear();
        self.destination_katakana.clear();
        self.destination_forward_katakana.clear();
        self.destination_backward_katakana.clear();
        self.destination_jeita.clear();
        self.destination_forward_jeita.clear();
        self.destination_backward_jeita.clear();
        self.destination_nt_sampa.clear();
        self.destination_forward_nt_sampa.clear();
        self.destination_backward_nt_sampa.clear();
        self.destination_ref_ipa.clear();
        self.destination_ref_to_ipa.clear();
        self.destination_street_ipa.clear();
        self.destination_street_to_ipa.clear();
        self.junction_ref_ipa.clear();
        self.junction_name_ipa.clear();
        self.destination_ref_nt_sampa.clear();
        self.destination_ref_to_nt_sampa.clear();
        self.destination_street_nt_sampa.clear();
        self.destination_street_to_nt_sampa.clear();
        self.junction_ref_nt_sampa.clear();
        self.junction_name_nt_sampa.clear();
        self.destination_ref_katakana.clear();
        self.destination_ref_to_katakana.clear();
        self.destination_street_katakana.clear();
        self.destination_street_to_katakana.clear();
        self.junction_ref_katakana.clear();
        self.junction_name_katakana.clear();
        self.destination_ref_jeita.clear();
        self.destination_ref_to_jeita.clear();
        self.destination_street_jeita.clear();
        self.destination_street_to_jeita.clear();
        self.junction_ref_jeita.clear();
        self.junction_name_jeita.clear();
        self.r#ref.clear();
        self.ref_language.clear();
        self.ref_w_lang.clear();
        self.ref_left.clear();
        self.ref_right.clear();
        self.ref_lang_left.clear();
        self.ref_lang_right.clear();
        self.ref_left_w_lang.clear();
        self.ref_right_w_lang.clear();
        self.int_ref.clear();
        self.int_ref_language.clear();
        self.int_ref_w_lang.clear();
        self.int_ref_left.clear();
        self.int_ref_right.clear();
        self.int_ref_lang_left.clear();
        self.int_ref_lang_right.clear();
        self.int_ref_left_w_lang.clear();
        self.int_ref_right_w_lang.clear();
        self.direction.clear();
        self.int_direction.clear();
        self.direction_pronunciation.clear();
        self.int_direction_pronunciation.clear();
    }

    /// The strings `graph_parser::node` clears before processing a node.
    pub(super) fn reset_for_node(&mut self) {
        self.r#ref.clear();
        self.ref_language.clear();
        self.ref_w_lang.clear();
        self.name.clear();
        self.language.clear();
        self.name_w_lang.clear();
        self.name_ipa.clear();
        self.ref_ipa.clear();
        self.name_nt_sampa.clear();
        self.ref_nt_sampa.clear();
        self.name_katakana.clear();
        self.ref_katakana.clear();
        self.name_jeita.clear();
        self.ref_jeita.clear();
    }
}
