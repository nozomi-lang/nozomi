//! Layers of dots, as `image` has them.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot(pub [u8; 3]);

pub trait View {
    type Dot;
    fn dot(&self) -> Self::Dot;
}
pub trait Canvas: View {
    fn set(&mut self, dot: Self::Dot);
}

#[derive(Debug, Clone)]
pub struct Layer<D> {
    pub dot: D,
}
impl<D> Layer<D> {
    pub fn new(dot: D) -> Layer<D> {
        Layer { dot }
    }
}
impl<D: Copy> View for Layer<D> {
    type Dot = D;
    fn dot(&self) -> D {
        self.dot
    }
}
impl<D: Copy> Canvas for Layer<D> {
    fn set(&mut self, dot: D) {
        self.dot = dot;
    }
}

/// `J` has the dots of `I`.
pub fn overlay<I, J>(bottom: &mut I, top: &J)
where
    I: Canvas,
    J: View<Dot = I::Dot>,
{
    bottom.set(top.dot());
}
