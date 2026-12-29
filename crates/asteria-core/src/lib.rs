//! Asteria core: binary catalog schemas, HEALPix cone queries, astrometry,
//! projections, solar-system ephemeris and observing calculations.
pub mod catalog;
pub mod compass;
pub mod coords;
pub mod elp_data;
pub mod ephemeris;
pub mod ephemeris_data;
pub mod observing;
pub mod projection;
pub mod schema;

pub use catalog::{CatalogSet, ConstellationDb, DsoDb, MetaStore, SearchHit, StarDb};
pub use compass::{ViewFrame, ViewState};
pub use coords::{Observer, Observer as Location};
pub use ephemeris::{body_position, Body, BodyPosition};
pub use projection::{Orientation, Projection, ProjectionKind};
