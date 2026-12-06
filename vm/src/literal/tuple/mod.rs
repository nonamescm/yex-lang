pub mod methods;

use crate::{Value, gc::GcRef};

#[derive(Debug, PartialEq, Clone, Copy)]
/// A yex tuple
pub struct Tuple(pub GcRef<[Value]>);

impl From<Vec<Value>> for Tuple {
    fn from(vec: Vec<Value>) -> Self {
        Tuple(GcRef::from_vec(vec))
    }
}

impl Tuple {
    /// Returns the length of the tuple
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// checks if self is `unit` (a.k.a. empty tuple)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn mark(&mut self) {
        for mut value in self.0.iter().copied() {
            value.mark_children();
        }
        self.0.mark();
    }
}

impl std::fmt::Display for Tuple {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "({})",
            self.0
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}
