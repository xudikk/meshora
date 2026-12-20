//! Meshora command line tool. See `meshora --help`.
fn main() {
    meshora::cli::run(std::env::args().skip(1).collect());
}
