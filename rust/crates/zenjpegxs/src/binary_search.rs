//! BinarySearch.c. Preserve the search trajectory used by release rate control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Begin,
    TooSmall,
    TooBig,
    OutOfRange,
}
pub(crate) enum SearchResult {
    Continue(u32),
    Found(u32),
    Error,
}
pub(crate) struct BinarySearch {
    beg: i32,
    end: i32,
    below: bool,
    best: i32,
    last: i32,
    step: i32,
}
impl BinarySearch {
    pub(crate) fn new(beg: u32, end: u32, below: bool, step: u32) -> Self {
        Self {
            beg: beg as i32,
            end: end as i32,
            below,
            best: -1,
            last: -1,
            step: if step != 0 {
                step as i32
            } else {
                ((end - beg) / 2) as i32
            },
        }
    }
    pub(crate) fn next(&mut self, result: Step) -> SearchResult {
        if result == Step::TooSmall {
            if self.below && (self.best == -1 || self.best < self.last) {
                self.best = self.last;
            }
            if self.end >= self.last + 1 {
                self.beg = self.last + 1;
            } else {
                return self.finish();
            }
        } else if result == Step::TooBig || result == Step::OutOfRange {
            if result == Step::TooBig && !self.below && (self.best == -1 || self.best > self.last) {
                self.best = self.last;
            }
            if self.beg <= self.last - 1 {
                self.end = self.last - 1;
            } else {
                return self.finish();
            }
        }
        if self.step > self.end - self.beg {
            self.step = (self.end - self.beg + 1) / 2;
        }
        self.last = self.step + self.beg;
        SearchResult::Continue(self.last as u32)
    }
    fn finish(&self) -> SearchResult {
        if self.best == -1 {
            SearchResult::Error
        } else {
            SearchResult::Found(self.best as u32)
        }
    }
}
