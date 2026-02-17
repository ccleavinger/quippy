use crate::game::{self, GamePhase, GameState};
use axum::{
    extract::{Query, State},
    response::{Html, IntoResponse},
    routing::{get, post},
    Router, Form,
};
use serde::Deserialize;
use std::{cell::Cell, net::SocketAddr, sync::{LazyLock, Mutex}};
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;
use tower_http::services::ServeDir;

type SharedState = Arc<RwLock<GameState>>;
type EventSender = broadcast::Sender<String>;

pub async fn run_server(game_state: SharedState, tx: EventSender) {
    let app = Router::new()
        .route("/", get(index))
        .route("/join", post(join_game))
        .route("/start", post(start_game))
        .route("/host-controls", get(host_controls))
        .route("/player-view", get(player_view))
        .route("/submit-answer", post(submit_answer))
        .route("/vote", post(vote))
        .nest_service("/static", ServeDir::new("static"))
        .with_state((game_state, tx));

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    println!("===========================================");
    println!("Server running on http://0.0.0.0:3000");
    println!("Players can join from their phones!");
    println!("===========================================");
    
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

#[derive(Deserialize)]
struct JoinForm {
    name: String,
}

async fn join_game(
    State((game_state, tx)): State<(SharedState, EventSender)>,
    Form(form): Form<JoinForm>,
) -> impl IntoResponse {
    println!("Player joining: {}", form.name);
    
    let mut state = game_state.write().unwrap();
    let player_id = state.add_player(form.name.clone());
    println!("Player ID assigned: {}", player_id);
    drop(state);
    
    let _ = tx.send("player_joined".to_string());
    
    Html(format!(
        r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
            <h2>Welcome, {}!</h2>
            <p>Waiting for game to start...</p>
            <p class="player-id">Your ID: {}</p>
        </div>"#,
        player_id, form.name, player_id
    ))
}

async fn start_game(
    State((game_state, tx)): State<(SharedState, EventSender)>,
) -> impl IntoResponse {
    println!("Starting game!");
    
    let mut state = game_state.write().unwrap();
    state.start_game();
    println!("Game phase: {:?}", state.phase);
    drop(state);
    
    let _ = tx.send("game_started".to_string());
    
    Html(r#"<div hx-get="/host-controls" hx-trigger="load" hx-swap="outerHTML">
        <p class="success-msg">Game started! ✓</p>
    </div>"#)
}

async fn host_controls(
    State((game_state, _tx)): State<(SharedState, EventSender)>,
) -> impl IntoResponse {
    let state = game_state.read().unwrap();
    
    let html = match state.phase {
        GamePhase::Lobby if state.players.len() >= 4 => {
            let player_count = format!("{} players ready", state.players.len());
            format!(r##"<div id="host-controls" hx-get="/host-controls" hx-trigger="every 3s" hx-swap="outerHTML">
                <div class="host-section">
                    <p class="player-count">{}</p>
                    <button hx-post="/start" hx-target="#host-controls" class="start-btn">Start Game</button>
                </div>
            </div>"##, player_count)
        }
        GamePhase::Lobby => {
            r#"<div id="host-controls" hx-get="/host-controls" hx-trigger="every 3s" hx-swap="outerHTML">
                <p class="waiting-msg">Waiting for at least 4 players...</p>
            </div>"#.to_string()
        }
        _ => {
            String::from(r#"<div id="host-controls"></div>"#)
        }
    };
    
    Html(html)
}

#[derive(Deserialize)]
struct PlayerQuery {
    player_id: String,
}

static PREV_PHASE: LazyLock<Mutex<Cell<GamePhase>>> = LazyLock::new(|| {
    Mutex::new(Cell::new(GamePhase::default()))
});

async fn player_view(
    State((game_state, _tx)): State<(SharedState, EventSender)>,
    Query(query): Query<PlayerQuery>,
) -> impl IntoResponse {
    // println!("Player view requested for: {}", query.player_id);
    
    let state = game_state.read().unwrap();
    
    // no shot this is performant
    if <std::cell::Cell<game::GamePhase> as Clone>::clone(PREV_PHASE.lock().as_ref().unwrap()).into_inner() != state.phase {
        *PREV_PHASE.lock().unwrap().get_mut() = state.phase;
        println!("Current game phase: {:?}", state.phase);
    }
    
    let html = match state.phase {
        GamePhase::Lobby => {
            format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                <h2>Waiting in lobby...</h2>
                <p>{} players connected</p>
            </div>"#, query.player_id, state.players.len())
        }
        GamePhase::Writing => {
            let prompts = state.get_player_prompts(&query.player_id);
            let answered: Vec<_> = state.responses.iter()
                .filter(|r| r.player_id == query.player_id)
                .map(|r| r.prompt_id)
                .collect();
            
            println!("Player {} has answered: {:?}", query.player_id, answered);
            println!("Available prompts: {:?}", prompts.len());
            
            if answered.len() >= 2 {
                format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                    <h2>✓ Answers submitted!</h2>
                    <p>Waiting for other players...</p>
                </div>"#, query.player_id)
            } else {
                let mut html = String::from(r#"<div id="player-info">"#);
                html.push_str("<h2>Write Your Answers!</h2>");
                
                for prompt in prompts.iter() {
                    if !answered.contains(&prompt.0) {
                        println!("Showing prompt {} to player {}", prompt.0, query.player_id);
                        html.push_str(&format!(r##"
                            <form hx-post="/submit-answer" hx-swap="outerHTML" hx-target="#player-info" hx-indicator="#submit-indicator">
                                <input type="hidden" name="player_id" value="{}">
                                <input type="hidden" name="prompt_id" value="{}">
                                <p><strong>Prompt:</strong> {}</p>
                                <input type="text" name="answer" placeholder="Your answer..." required autocomplete="off">
                                <button type="submit">Submit Answer</button>
                                <div id="submit-indicator" class="htmx-indicator">Submitting...</div>
                            </form>
                        "##, query.player_id, prompt.0, prompt.1));
                        break; // Show one at a time
                    }
                }
                
                html.push_str("</div>");
                html
            }
        }
        GamePhase::Voting => {
            if let Some(matchup) = &state.current_matchup {
                if matchup.response1.player_id == query.player_id || 
                   matchup.response2.player_id == query.player_id {
                    format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                        <h2>This is your answer!</h2>
                        <p>Waiting for others to vote...</p>
                    </div>"#, query.player_id)
                } else if state.votes.contains_key(&query.player_id) {
                    format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                        <h2>✓ Vote submitted!</h2>
                        <p>Waiting for other players...</p>
                    </div>"#, query.player_id)
                } else {
                    format!(r##"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                        <h2>Vote for the Best Answer!</h2>
                        <p><strong>{}</strong></p>
                        <form hx-post="/vote" hx-swap="outerHTML" hx-target="#player-info">
                            <input type="hidden" name="player_id" value="{}">
                            <input type="hidden" name="vote_for" value="{}">
                            <button type="submit" class="vote-btn">{}</button>
                        </form>
                        <form hx-post="/vote" hx-swap="outerHTML" hx-target="#player-info">
                            <input type="hidden" name="player_id" value="{}">
                            <input type="hidden" name="vote_for" value="{}">
                            <button type="submit" class="vote-btn">{}</button>
                        </form>
                    </div>"##, 
                    query.player_id,
                    matchup.prompt,
                    query.player_id,
                    matchup.response1.player_id,
                    matchup.response1.text,
                    query.player_id,
                    matchup.response2.player_id,
                    matchup.response2.text)
                }
            } else {
                format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                    <h2>Waiting...</h2>
                </div>"#, query.player_id)
            }
        }
        GamePhase::Results | GamePhase::GameOver => {
            let player = state.players.get(&query.player_id);
            let score = player.map(|p| p.score).unwrap_or(0);
            format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="every 2s" hx-swap="outerHTML">
                <h2>Your Score: {}</h2>
                <p>Check the main screen for results!</p>
            </div>"#, query.player_id, score)
        }
    };
    
    Html(html)
}

#[derive(Deserialize)]
struct AnswerForm {
    player_id: String,
    prompt_id: usize,
    answer: String,
}

async fn submit_answer(
    State((game_state, tx)): State<(SharedState, EventSender)>,
    Form(form): Form<AnswerForm>,
) -> impl IntoResponse {
    println!("Answer submitted - Player: {}, Prompt: {}, Answer: {}", 
             form.player_id, form.prompt_id, form.answer);
    
    let mut state = game_state.write().unwrap();
    state.add_response(form.player_id.clone(), form.prompt_id, form.answer);
    
    println!("Total responses: {}", state.responses.len());
    
    if state.all_players_submitted() {
        println!("All players submitted! Starting voting phase.");
        state.start_voting();
        let _ = tx.send("voting_started".to_string());
    }
    
    drop(state);
    
    Html(format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="load" hx-swap="outerHTML">
        <p>Answer submitted!</p>
    </div>"#, form.player_id))
}

#[derive(Deserialize)]
struct VoteForm {
    player_id: String,
    vote_for: String,
}

async fn vote(
    State((game_state, tx)): State<(SharedState, EventSender)>,
    Form(form): Form<VoteForm>,
) -> impl IntoResponse {
    println!("Vote submitted - Player: {} voted for: {}", form.player_id, form.vote_for);
    
    let mut state = game_state.write().unwrap();
    state.vote(form.player_id.clone(), form.vote_for);
    
    println!("Total votes: {}", state.votes.len());
    
    if state.all_players_voted() {
        println!("All players voted! Tallying votes.");
        state.tally_votes();
        let _ = tx.send("votes_tallied".to_string());
    }
    
    drop(state);
    
    Html(format!(r#"<div id="player-info" hx-get="/player-view?player_id={}" hx-trigger="load" hx-swap="outerHTML">
        <p>Vote submitted!</p>
    </div>"#, form.player_id))
}