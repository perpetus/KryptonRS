use std::fmt;

/// A point in DIPs. Conversion to physical pixels happens at the platform boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A rectangle in DIPs, with the right and bottom edges excluded from hit testing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[must_use]
    pub const fn right(self) -> f32 {
        self.x + self.width
    }

    #[must_use]
    pub const fn bottom(self) -> f32 {
        self.y + self.height
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    #[must_use]
    pub const fn contains(self, point: Point) -> bool {
        point.x >= self.x && point.y >= self.y && point.x < self.right() && point.y < self.bottom()
    }

    #[must_use]
    pub const fn inset_edges(self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            x: self.x + left,
            y: self.y + top,
            width: (self.width - left - right).max(0.0),
            height: (self.height - top - bottom).max(0.0),
        }
    }

    #[must_use]
    pub const fn inset(self, all: f32) -> Self {
        self.inset_edges(all, all, all, all)
    }

    #[must_use]
    pub const fn offset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{{x={} y={} w={} h={}}}",
            self.x, self.y, self.width, self.height
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContentBounds {
    pub rect: Rect,
    pub top_radius: f32,
    pub bottom_radius: f32,
}
