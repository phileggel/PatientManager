use patient_manager_app::shared::{create_specta_builder, export_bindings};

/// Writes `src/bindings.ts` without starting the application, as `main.rs` does in a debug
/// build. Run by `just generate-types`.
fn main() {
    export_bindings(&create_specta_builder()).expect("Failed to export TypeScript bindings");
    println!("✅ TypeScript bindings generated");
}
