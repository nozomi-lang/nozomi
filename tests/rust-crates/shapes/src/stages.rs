//! A scope for work that borrows, as the one of `crossbeam` is.

use std::cell::RefCell;

type Work<'env> = Box<dyn FnOnce(&Stage<'env>) + 'env>;

pub struct Stage<'env> {
    left: RefCell<Vec<Work<'env>>>,
}

/// Runs what `f` starts after it is done.
pub fn stage<'env, F, R>(f: F) -> Result<R, String>
where
    F: FnOnce(&Stage<'env>) -> R,
{
    let stage = Stage { left: RefCell::new(vec![]) };
    let made = f(&stage);

    loop {
        let Some(work) = stage.left.borrow_mut().pop() else { return Ok(made) };
        work(&stage);
    }
}

impl<'env> Stage<'env> {
    pub fn start<F>(&self, work: F) -> usize
    where
        F: FnOnce(&Stage<'env>) + 'env,
    {
        self.left.borrow_mut().push(Box::new(work));
        self.left.borrow().len()
    }
}
