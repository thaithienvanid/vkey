//! Typed text that is wiped from memory when it is no longer needed.

use alloc::string::String;
use core::ops::Deref;
use zeroize::Zeroize;

/// A string that wipes its old content whenever that is dropped or replaced. Growing beyond the
/// capacity would leave a copy behind, so make it large enough.
pub(crate) struct Secret(String);

impl Secret {
    pub fn with_capacity(bytes: usize) -> Self {
        Self(String::with_capacity(bytes))
    }

    pub fn push(&mut self, ch: char) {
        self.0.push(ch);
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    pub fn clear(&mut self) {
        self.0.zeroize();
    }

    pub fn set(&mut self, mut text: String) {
        self.clear();
        self.0.push_str(&text);
        text.zeroize();
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        let mut copy = Self::with_capacity(self.0.capacity());
        copy.0.push_str(&self.0);
        copy
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Deref for Secret {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}
