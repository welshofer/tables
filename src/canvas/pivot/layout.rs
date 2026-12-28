use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::canvas) struct Layout {
    pub(in crate::canvas) grand_totals: [bool; 2],
    pub(in crate::canvas) repeat_names: bool,
    pub(in crate::canvas) zero: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            grand_totals: [true; 2],
            repeat_names: false,
            zero: false,
        }
    }
}
