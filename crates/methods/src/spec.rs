//! What an input method is.

use alloc::vec::Vec;
use serde::{Deserialize, Serialize};
use smol_str::SmolStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneOp {
    Acute,
    Grave,
    Hook,
    Tilde,
    Dot,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRules {
    pub circumflex_same_key: Vec<char>,
    pub circumflex_keys: Vec<char>,
    pub horn_keys: Vec<char>,
    pub breve_keys: Vec<char>,
    pub stroke_same_key: bool,
    pub stroke_keys: Vec<char>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodSpec {
    pub id: SmolStr,
    pub name: SmolStr,
    pub standalone_w_to_u_horn: bool,
    pub bracket_shortcuts: bool,
    pub tones: Vec<(char, ToneOp)>,
    pub marks: MarkRules,
}
