//! Intent journal startup: owned migration and verified durability settings.

use demo_ports::Error;
use rusqlite::Connection;

use crate::schema::{self, INTENT_APPLICATION_ID, INTENT_MIGRATIONS};

pub(super) fn configure(connection: &mut Connection) -> Result<(), Error> {
    schema::initialize(connection, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true)
}
