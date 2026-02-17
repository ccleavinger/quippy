use crate::game::{self, GamePhase, GameState};
use local_ip_address::local_ip;
use qrcode::QrCode;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::{Canvas, Texture, TextureCreator};
use sdl2::surface::Surface;
use sdl2::ttf::Font;
use sdl2::video::{Window, WindowContext};
use std::cell::Cell;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::broadcast;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

pub fn run_display(game_state: Arc<RwLock<GameState>>, mut rx: broadcast::Receiver<String>) {
    println!("Initializing SDL...");
    
    let sdl_context = sdl2::init().unwrap();
    let video_subsystem = sdl_context.video().unwrap();
    let ttf_context = sdl2::ttf::init().unwrap();

    println!("Creating window...");
    
    let window = video_subsystem
        .window("Quippy", WIDTH, HEIGHT)
        .position_centered()
        .build()
        .unwrap();

    let mut canvas = window.into_canvas().build().unwrap();
    let texture_creator = canvas.texture_creator();

    // Get the IP and generate QR code once at startup
    let ip_url = match local_ip() {
        Ok(ip) => format!("http://{ip}:3000"),
        Err(_) => "http://127.0.0.1:3000".to_owned(),
    };
    
    let qr_texture = generate_qr_texture(&texture_creator, &ip_url);

    let font_path = "Minecraft.ttf";
    let font_result = ttf_context.load_font(font_path, 32);
    
    if font_result.is_err() {
        println!("Warning: Could not load font, using basic rendering");
    }

    let mut event_pump = sdl_context.event_pump().unwrap();
    
    println!("SDL Display ready!");

    'running: loop {
        let delta = 1.0/60.0;

        for event in event_pump.poll_iter() {
            use sdl2::event::Event;
            use sdl2::keyboard::Keycode;

            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,
                Event::KeyDown {
                    keycode: Some(_),
                    ..
                } => {
                    let mut state = game_state.write().unwrap();
                    
                    

                    match state.phase {
                        GamePhase::Lobby => state.start_game(),
                        GamePhase::Results => state.advance_matchup(),
                        GamePhase::Voting if state.all_players_voted() => state.phase = GamePhase::Results,
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        if let Ok(event) = rx.try_recv() {
            println!("Display received event: {}", event);
        }

        canvas.set_draw_color(Color::RGB(30, 30, 50));
        canvas.clear();

        let state = game_state.read().unwrap();

        if let Ok(ref font) = font_result {
            // Pass the QR texture and IP string to the renderer
            render_with_font(&mut canvas, &texture_creator, font, &state, qr_texture.as_ref(), &ip_url);
        } else {
            render_without_font(&mut canvas, &state);
        }

        canvas.present();
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn render_with_font(
    canvas: &mut Canvas<Window>,
    texture_creator: &TextureCreator<WindowContext>,
    font: &Font,
    state: &GameState,
    qr_texture: Option<&Texture>,
    ip_url: &str,
) {
    match state.phase {
        GamePhase::Lobby => {
            // Adjusting Y positions to fit the QR code
            render_text(canvas, texture_creator, font, "QUIPPY", 50, WIDTH / 2, 40, Color::RGB(255, 200, 0), true);

            // Draw QR Code if available
            if let Some(tex) = qr_texture {
                let query = tex.query();
                let x = (WIDTH / 2) - (query.width / 2);
                let y = 110;
                canvas.copy(tex, None, Rect::new(x as i32, y as i32, query.width, query.height)).unwrap();
            }

            let connect_txt = format!("Connect at: {ip_url}");
            render_text(canvas, texture_creator, font, &connect_txt, 28, WIDTH / 2, 330, Color::RGB(200, 200, 200), true);
            
            let player_count = format!("Players: {}", state.players.len());
            render_text(canvas, texture_creator, font, &player_count, 32, WIDTH / 2, 380, Color::RGB(255, 255, 255), true);
            
            let mut y = 430;
            for player in state.players.values() {
                render_text(canvas, texture_creator, font, &player.name, 28, WIDTH / 2, y, Color::RGB(100, 255, 100), true);
                y += 40;
            }
            
            if state.players.len() >= 2 {
                render_text(canvas, texture_creator, font, "Press SPACE to start", 24, WIDTH / 2, HEIGHT - 60, Color::RGB(255, 255, 100), true);
            }
        }
        GamePhase::Writing => {
            let header = format!("ROUND {} - WRITING", state.round);
            render_text(canvas, texture_creator, font, &header, 48, WIDTH / 2, HEIGHT / 2 - 80, Color::RGB(255, 200, 100), true);
            
            let submitted = state.responses.len();
            let total = state.players.len() * 2;
            let progress = format!("{} / {} answers submitted", submitted, total);
            render_text(canvas, texture_creator, font, &progress, 32, WIDTH / 2, HEIGHT / 2, Color::RGB(200, 200, 200), true);
        }
        GamePhase::Voting => {
            if let Some(matchup) = &state.current_matchup {
                let round_info = format!("ROUND {} - {:.1}x POINTS", state.round, 1.0 + (state.round - 1) as f32 * 0.5);
                render_text(canvas, texture_creator, font, &round_info, 24, WIDTH / 2, 40, Color::RGB(100, 255, 255), true);
                render_text(canvas, texture_creator, font, &matchup.prompt, 36, WIDTH / 2, 100, Color::RGB(255, 200, 0), true);

                let timer_text = format!("Time: {}s", state.timer as i32);
                render_text(canvas, texture_creator, font, &timer_text, 32, WIDTH - 100, 50, Color::RGB(255, 100, 100), true);

                render_text(canvas, texture_creator, font, &matchup.prompt, 36, WIDTH / 2, 100, Color::RGB(255, 200, 0), true);
                
                // Response 1
                canvas.set_draw_color(Color::RGB(50, 50, 80));
                canvas.fill_rect(Rect::new(100, 250, 500, 200)).unwrap();
                render_text(canvas, texture_creator, font, &matchup.response1.text, 28, 350, 320, Color::RGB(255, 255, 255), true);
                
                let votes1 = state.votes.values().filter(|v| *v == &matchup.response1.player_id).count();
                let vote_text1 = format!("Votes: {}", votes1);
                render_text(canvas, texture_creator, font, &vote_text1, 24, 350, 400, Color::RGB(100, 255, 100), true);
                
                // Response 2
                canvas.set_draw_color(Color::RGB(50, 50, 80));
                canvas.fill_rect(Rect::new(680, 250, 500, 200)).unwrap();
                render_text(canvas, texture_creator, font, &matchup.response2.text, 28, 930, 320, Color::RGB(255, 255, 255), true);
                
                let votes2 = state.votes.values().filter(|v| *v == &matchup.response2.player_id).count();
                let vote_text2 = format!("Votes: {}", votes2);
                render_text(canvas, texture_creator, font, &vote_text2, 24, 930, 400, Color::RGB(100, 255, 100), true);
                
                let voted = state.votes.len();
                let total_voters = state.players.len() - 2; // Minus the two authors
                let progress = format!("{} / {} voted", voted, total_voters);
                render_text(canvas, texture_creator, font, &progress, 24, WIDTH / 2, 550, Color::RGB(200, 200, 200), true);
                
                

                if state.all_players_voted() {
                    render_text(canvas, texture_creator, font, "Press SPACE to continue", 24, WIDTH / 2, HEIGHT - 80, Color::RGB(255, 255, 100), true);
                }
            }
        }
        GamePhase::Results => {
            if let Some(matchup) = &state.current_matchup {
                let multiplier = 1.0 + (state.round - 1) as f32 * 0.5;
                let pts_per_vote = (100.0 * multiplier) as u32;

                render_text(canvas, texture_creator, font, &format!("ROUND {} RESULTS", state.round), 48, WIDTH / 2, 80, Color::RGB(255, 200, 0), true);
                render_text(canvas, texture_creator, font, &matchup.prompt, 32, WIDTH / 2, 150, Color::RGB(200, 200, 200), true);
                
                let votes1 = state.votes.values().filter(|v| *v == &matchup.response1.player_id).count() as u32;
                let votes2 = state.votes.values().filter(|v| *v == &matchup.response2.player_id).count() as u32;
                
                let player1 = state.players.get(&matchup.response1.player_id);
                let player2 = state.players.get(&matchup.response2.player_id);
                
                // Result 1
                canvas.set_draw_color(Color::RGB(50, 80, 50));
                canvas.fill_rect(Rect::new(100, 250, 500, 250)).unwrap();
                if let Some(p) = player1 {
                    render_text(canvas, texture_creator, font, &p.name, 28, 350, 280, Color::RGB(100, 255, 100), true);
                }
                render_text(canvas, texture_creator, font, &matchup.response1.text, 24, 350, 340, Color::RGB(255, 255, 255), true);
                let score1 = format!("+{} points ({} votes)", votes1 * pts_per_vote, votes1);
                render_text(canvas, texture_creator, font, &score1, 24, 350, 440, Color::RGB(255, 255, 100), true);
                
                // Result 2
                canvas.set_draw_color(Color::RGB(50, 80, 50));
                canvas.fill_rect(Rect::new(680, 250, 500, 250)).unwrap();
                if let Some(p) = player2 {
                    render_text(canvas, texture_creator, font, &p.name, 28, 930, 280, Color::RGB(100, 255, 100), true);
                }
                render_text(canvas, texture_creator, font, &matchup.response2.text, 24, 930, 340, Color::RGB(255, 255, 255), true);
                let score2 = format!("+{} points ({} votes)", votes2 * pts_per_vote, votes2);
                render_text(canvas, texture_creator, font, &score2, 24, 930, 440, Color::RGB(255, 255, 100), true);
                
                let footer = if state.matchup_index >= state.players.len() && state.round < state.total_rounds {
                    "Press SPACE for ROUND ".to_string() + &(state.round + 1).to_string()
                } else {
                    "Press SPACE to continue".to_string()
                };
                render_text(canvas, texture_creator, font, &footer, 24, WIDTH / 2, HEIGHT - 80, Color::RGB(255, 255, 100), true);
            }
        }
        GamePhase::GameOver => {
            render_text(canvas, texture_creator, font, "GAME OVER!", 64, WIDTH / 2, 100, Color::RGB(255, 200, 0), true);
            
            let mut players: Vec<_> = state.players.values().collect();
            players.sort_by(|a, b| b.score.cmp(&a.score));
            
            let mut y = 250;
            for (i, player) in players.iter().enumerate() {
                let text = format!("{}. {} - {} points", i + 1, player.name, player.score);
                render_text(canvas, texture_creator, font, &text, 32, WIDTH / 2, y, Color::RGB(255, 255, 255), true);
                y += 60;
            }
        }
    }
}

/// Helper function to generate an SDL texture from a URL string
fn generate_qr_texture<'a>(texture_creator: &'a TextureCreator<WindowContext>, url: &str) -> Option<Texture<'a>> {
    let code = QrCode::new(url.as_bytes()).ok()?;
    let size = code.width();
    let scale = 8; // Adjust this to change the QR code size (8 * 21+ modules)
    
    let mut surface = Surface::new(
        (size * scale) as u32,
        (size * scale) as u32,
        sdl2::pixels::PixelFormatEnum::RGB24,
    ).ok()?;

    // White background
    surface.fill_rect(None, Color::RGB(255, 255, 255)).ok()?;

    // Draw modules
    for y in 0..size {
        for x in 0..size {
            if code[(x, y)] == qrcode::types::Color::Dark {
                surface.fill_rect(
                    Rect::new((x * scale) as i32, (y * scale) as i32, scale as u32, scale as u32),
                    Color::RGB(0, 0, 0),
                ).ok()?;
            }
        }
    }
    
    texture_creator.create_texture_from_surface(&surface).ok()
}

#[allow(clippy::too_many_arguments)]
fn render_text(
    canvas: &mut Canvas<Window>,
    texture_creator: &TextureCreator<WindowContext>,
    font: &Font,
    text: &str,
    size: u16,
    x: u32,
    y: u32,
    color: Color,
    centered: bool,
) {
    let surface = font
        .render(text)
        .blended(color)
        .unwrap();
    let texture = texture_creator
        .create_texture_from_surface(&surface)
        .unwrap();
    
    let query = texture.query();
    let target_width = (query.width as f32 * (size as f32 / 32.0)) as u32;
    let target_height = (query.height as f32 * (size as f32 / 32.0)) as u32;
    
    let x_pos = if centered { x - target_width / 2 } else { x };
    
    canvas
        .copy(&texture, None, Rect::new(x_pos as i32, y as i32, target_width, target_height))
        .unwrap();
}

static PREV_PHASE: LazyLock<Mutex<Cell<GamePhase>>> = LazyLock::new(|| Mutex::new(Cell::new(GamePhase::default())));

fn render_without_font(canvas: &mut Canvas<Window>, state: &GameState) {
    // Fallback rendering with rectangles only
    let phase_text = match state.phase {
        GamePhase::Lobby => "LOBBY - Connect players",
        GamePhase::Writing => "WRITING PHASE",
        GamePhase::Voting => "VOTING PHASE",
        GamePhase::Results => "RESULTS",
        GamePhase::GameOver => "GAME OVER",
    };
    
    // Draw a simple colored rectangle as a visual indicator
    let color = match state.phase {
        GamePhase::Lobby => Color::RGB(100, 100, 200),
        GamePhase::Writing => Color::RGB(200, 200, 100),
        GamePhase::Voting => Color::RGB(100, 200, 100),
        GamePhase::Results => Color::RGB(200, 100, 200),
        GamePhase::GameOver => Color::RGB(200, 100, 100),
    };
    
    canvas.set_draw_color(color);
    canvas.fill_rect(Rect::new(WIDTH as i32 / 2 - 200, 50, 400, 100)).unwrap();
    
    if <std::cell::Cell<game::GamePhase> as Clone>::clone(PREV_PHASE.lock().as_ref().unwrap()).into_inner() != state.phase {
        *PREV_PHASE.lock().unwrap().get_mut() = state.phase;
        println!("Current phase: {}", phase_text);
    }
}