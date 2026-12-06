use std::ptr;

use crate::{Symbol, Tuple, YexModule, gc::GcRef};

#[derive(Debug)]
pub struct Tagged {
    pub module: GcRef<YexModule>,
    pub name: Symbol,
    pub tuple: Tuple,
}

impl PartialEq for Tagged {
    fn eq(&self, other: &Self) -> bool {
        ptr::addr_eq(self.module.inner(), other.module.inner())
            && self.name == other.name
            && self.tuple == other.tuple
    }
}
