pub(crate) mod methods;

use crate::{
    gc::GcRef,
    literal::{Value, nil},
};

type Link = Option<GcRef<Node>>;
#[derive(Clone, Debug, PartialEq, Copy)]
/// Yex lists implementation
pub struct List {
    head: Link,
}
#[derive(Clone, Debug, PartialEq, Copy)]
pub struct Node {
    elem: Value,
    next: Link,
}

impl List {
    /// Creates a List
    #[must_use]
    pub const fn new() -> Self {
        Self { head: None }
    }

    /// Checks if the list is empty
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.head.is_none()
    }

    /// Prepends a value to the start, returning the list
    #[must_use]
    pub fn prepend(&self, elem: Value) -> Self {
        let node = GcRef::new(Node {
            elem,
            next: self.head,
        });
        Self { head: Some(node) }
    }

    /// Returns the list tail
    #[must_use]
    pub fn tail(&self) -> Self {
        let tail = self.head.as_ref().map_or_default(|node| node.next);
        Self { head: tail }
    }

    /// Returns the current element
    #[must_use]
    pub fn head(&self) -> Option<Value> {
        self.head.as_ref().map(|node| node.elem)
    }

    /// Returns a index into the list
    #[must_use]
    pub fn index(&self, index: usize) -> Value {
        if index == 0 {
            self.head().unwrap_or_else(nil)
        } else {
            let tail = self.tail();
            if tail.is_empty() {
                nil()
            } else {
                tail.index(index - 1)
            }
        }
    }

    /// Returns the list length
    #[must_use]
    pub fn len(&self) -> usize {
        let mut xs = self.head.as_ref();
        let mut count = 0;
        while xs.is_some() {
            xs = xs.unwrap().next.as_ref();
            count += 1;
        }
        count
    }

    /// Converts list to Vec
    #[must_use]
    pub fn to_vec(&self) -> Vec<Value> {
        let mut vec = vec![];
        let mut head = *self;
        while head.head().is_some() {
            vec.push(head.head().unwrap());
            head = head.tail();
        }
        vec
    }

    /// Iterate over all elements of `self`
    #[must_use]
    pub fn iter(&self) -> Iter {
        Iter { next: self.head }
    }

    /// Reverses `self` without consuming it
    #[must_use]
    pub fn rev(&self) -> Self {
        let mut node = self.head.as_ref();
        let mut list = Self::new();
        while let Some(elem) = node {
            list = list.prepend(elem.elem);
            node = elem.next.as_ref();
        }
        list
    }

    /// drop n items from Self
    #[must_use]
    pub fn drop(&self, mut len: usize) -> Self {
        let mut head = self.head;
        while len > 0 {
            head = head.and_then(|node| node.next);
            len -= 1;
        }

        Self { head }
    }

    /// collect the list into a string, separating elements with `sep`
    #[must_use]
    pub fn join(&self, sep: &str) -> String {
        let mut head = self.head.as_ref();
        let mut str = String::new();

        while let Some(node) = head {
            match &node.elem {
                Value::Str(s) => str.push_str(s),
                val => str.push_str(&val.to_string()),
            }

            if node.next.is_some() {
                str.push_str(sep);
            }

            head = node.next.as_ref();
        }

        str
    }

    pub(crate) fn mark_children(&self) {
        let mut current = self.head;

        while let Some(mut node) = current {
            if node.is_marked() {
                break;
            }

            node.mark();
            (*node).clone().elem.mark_children();
            current = node.next;
        }
    }
}

impl std::fmt::Display for List {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[")?;
        for (len, value) in self.iter().enumerate() {
            if len == self.len() - 1 {
                write!(f, "{value}")?;
            } else {
                write!(f, "{value}, ")?;
            }
        }
        write!(f, "]")
    }
}

pub struct Iter {
    next: Option<GcRef<Node>>,
}

impl Iterator for Iter {
    type Item = Value;
    fn next(&mut self) -> Option<Self::Item> {
        self.next.map(|node| {
            self.next = node.next;
            node.elem
        })
    }
}

impl FromIterator<Value> for List {
    fn from_iter<T: IntoIterator<Item = Value>>(iter: T) -> Self {
        let mut list = Self::new();
        for item in iter {
            list = list.prepend(item);
        }
        list
    }
}

impl IntoIterator for &List {
    type Item = Value;
    type IntoIter = Iter;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}
