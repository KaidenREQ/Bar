//! Platform-independent core of the Dynamic Island app.
//!
//! Everything here is pure logic so it can be unit-tested without Windows:
//! track selection, time formatting, pet state machine, spring physics, beat detection,
//! timer, battery alerts, album-art color, autostart (behind a trait), configuration.
pub mod autostart;
pub mod battery;
pub mod beat;
pub mod clock;
pub mod color;
pub mod config;
pub mod pet;
pub mod select;
pub mod spring;
pub mod timer;
pub mod track;
