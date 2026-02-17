// main.rs
mod server;
mod game;
mod display;

use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

fn main() {
    // Create shared game state
    let game_state = Arc::new(RwLock::new(game::GameState::new()));
    
    // Create broadcast channel for game events
    let (tx, rx) = broadcast::channel(100);
    
    // Clone for different threads
    let game_state_display = game_state.clone();
    let game_state_server = game_state.clone();
    
    // Spawn web server in a separate thread
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            server::run_server(game_state_server, tx).await;
        });
    });
    
    println!("Server thread spawned, starting SDL display...");
    
    // Run SDL display on main thread (SDL requires main thread on some platforms)
    display::run_display(game_state_display, rx);
}   