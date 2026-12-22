//! Kis próba: Moonlight indítása külön programként, és visszatérés a Home gombbal.
//! Nem a végleges app része. A leírás a README.md fájlban van.

#[cfg(windows)]
mod proba;

#[cfg(windows)]
fn main() {
    std::process::exit(proba::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Ez a próba csak Windowson fut.");
    std::process::exit(1);
}
