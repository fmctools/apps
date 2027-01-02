#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Model {
    pub count: u16,
}

impl Model {
    pub fn add(&mut self) {
        self.count = self.count.saturating_add(1).min(9999);
    }

    pub fn subtract(&mut self) {
        self.count = self.count.saturating_sub(1);
    }
}