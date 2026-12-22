use srs_core::new_card;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn init_srs_wasm() {
    console_error_panic_hook::set_once();
    wasm_logger::init(wasm_logger::Config::default());
}

/// Makes the cards the popup adds. Reviews run in the app (`yomeru-core`).
#[wasm_bindgen]
pub struct SrsEngine {}

#[wasm_bindgen]
impl SrsEngine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> SrsEngine {
        SrsEngine {}
    }

    /// Create a new SrsCard for an entry being added.
    /// `sequence` is the JMdict ent_seq of the entry.
    /// Returns the card as a JS object.
    pub fn new_card(&self, sequence: u32, now_ms: f64) -> Result<JsValue, JsError> {
        let card = new_card(sequence, now_ms);
        serde_wasm_bindgen::to_value(&card).map_err(|e| JsError::new(&e.to_string()))
    }
}
