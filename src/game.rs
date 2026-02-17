use rand::seq::SliceRandom;
use rand::thread_rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use uuid::Uuid;

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum GamePhase {
    #[default]
    Lobby,
    Writing,
    Voting,
    Results,
    GameOver,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub score: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub player_id: String,
    pub prompt_id: usize,
    pub text: String,
    pub votes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Matchup {
    pub prompt: String,
    pub prompt_id: usize,
    pub response1: Response,
    pub response2: Response,
}

pub struct GameState {
    pub phase: GamePhase,
    pub players: HashMap<String, Player>,
    pub votes: HashMap<String, String>,
    pub player_assignments: HashMap<String, [usize; 2]>,
    pub prompts: Vec<String>,
    pub responses: Vec<Response>,
    pub current_matchup: Option<Matchup>,
    pub matchup_index: usize,
    pub round: usize,
    pub total_rounds: usize,
    pub timer: f32,
}

impl GameState {
    pub fn new() -> Self {
        let prompts = load_prompts();
        GameState {
            phase: GamePhase::Lobby,
            players: HashMap::new(),
            prompts,
            responses: Vec::new(),
            current_matchup: None,
            matchup_index: 0,
            round: 1,
            total_rounds: 3,
            timer: 0.0,
            votes: HashMap::new(),
            player_assignments: HashMap::new(),
        }
    }

    pub fn add_player(&mut self, name: String) -> String {
        let id = Uuid::new_v4().to_string();
        let player = Player { id: id.clone(), name, score: 0 };
        self.players.insert(id.clone(), player);
        id
    }

    pub fn start_game(&mut self) {
        if self.players.len() >= 4 {
            self.round = 1;
            self.setup_round();
        }
    }

    pub fn setup_round(&mut self) {
        println!("Setting up Round {}", self.round);
        self.phase = GamePhase::Writing;
        self.responses.clear();
        self.player_assignments.clear();
        self.matchup_index = 0;

        let mut player_ids: Vec<String> = self.players.keys().cloned().collect();
        player_ids.sort();

        let n = player_ids.len();
        let offset = (self.round - 1) * n;

        for (i, id) in player_ids.iter().enumerate() {
            // Assign two unique prompt indices per player that haven't been used
            let p1 = offset + i;
            let p2 = offset + (i + 1) % n;
            self.player_assignments.insert(id.clone(), [p1, p2]);
        }
    }

    pub fn add_response(&mut self, player_id: String, prompt_id: usize, text: String) {
        let response = Response { player_id, prompt_id, text, votes: 0 };
        self.responses.push(response);
    }

    pub fn all_players_submitted(&self) -> bool {
        if self.players.is_empty() { return false; }
        self.responses.len() >= self.players.len() * 2
    }

    pub fn start_voting(&mut self) {
        if self.responses.is_empty() { return; }
        self.phase = GamePhase::Voting;
        self.matchup_index = 0;
        self.votes.clear();
        self.next_matchup();
    }

    pub fn next_matchup(&mut self) -> bool {
        let n_players = self.players.len();
        
        if self.matchup_index < n_players {
            // Calculate actual prompt ID based on round and index
            let current_prompt_id = (self.round - 1) * n_players + self.matchup_index;
            
            let prompt_responses: Vec<Response> = self.responses.iter()
                .filter(|r| r.prompt_id == current_prompt_id)
                .cloned()
                .collect();

            if prompt_responses.len() == 2 {
                self.current_matchup = Some(Matchup {
                    prompt: self.prompts.get(current_prompt_id).cloned().unwrap_or_else(|| "Out of prompts!".to_string()),
                    prompt_id: current_prompt_id,
                    response1: prompt_responses[0].clone(),
                    response2: prompt_responses[1].clone(),
                });
                self.votes.clear();
                self.timer = 20.0;
                self.matchup_index += 1;
            } else {
                self.matchup_index += 1;
                return self.next_matchup();
            }
            true
        } else {
            self.phase = GamePhase::Results;
            false
        }
    }

    pub fn vote(&mut self, player_id: String, response_player_id: String) {
        if let Some(matchup) = &self.current_matchup {
            if matchup.response1.player_id == player_id || matchup.response2.player_id == player_id {
                return;
            }
            self.votes.insert(player_id, response_player_id);
        }
    }

    pub fn all_players_voted(&self) -> bool {
        if let Some(matchup) = &self.current_matchup {
            let eligible_voters = self.players.len() - 2;
            self.votes.len() >= eligible_voters
        } else {
            false
        }
    }

    pub fn tally_votes(&mut self) {
        if let Some(matchup) = &self.current_matchup {
            let mut votes1 = 0;
            let mut votes2 = 0;
            for voted_for in self.votes.values() {
                if voted_for == &matchup.response1.player_id { votes1 += 1; }
                else if voted_for == &matchup.response2.player_id { votes2 += 1; }
            }
            
            // Calculate multiplier: R1=1.0x, R2=1.5x, R3=2.0x
            let multiplier = 1.0 + (self.round - 1) as f32 * 0.5;
            let base_points = 100.0 * multiplier;

            if let Some(player) = self.players.get_mut(&matchup.response1.player_id) {
                player.score += (votes1 as f32 * base_points) as u32;
            }
            if let Some(player) = self.players.get_mut(&matchup.response2.player_id) {
                player.score += (votes2 as f32 * base_points) as u32;
            }
        }
    }

    pub fn advance_matchup(&mut self) {
        if !self.next_matchup() {
            if self.round < self.total_rounds {
                self.round += 1;
                self.setup_round();
            } else {
                self.phase = GamePhase::GameOver;
            }
        }
    }

    pub fn get_player_prompts(&self, player_id: &str) -> Vec<(usize, String)> {
        let mut available = Vec::new();
        if let Some(assigned_indices) = self.player_assignments.get(player_id) {
            let answered_ids: Vec<usize> = self.responses.iter()
                .filter(|r| r.player_id == player_id)
                .map(|r| r.prompt_id)
                .collect();

            for &idx in assigned_indices {
                if !answered_ids.contains(&idx)
                && let Some(prompt_text) = self.prompts.get(idx) {
                    available.push((idx, prompt_text.clone()));
                }
            }
        }
        available
    }
}

fn load_prompts() -> Vec<String> {
    // Note: To support 4 players across 3 rounds, you need at least 12 unique prompts in prompts.txt
    match fs::read_to_string("prompts.txt") {
        Ok(content) => {
            let mut v = content.lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
            v.shuffle(&mut thread_rng());
            v
        },
        Err(_) => vec![
            "The worst thing to say on a first date".to_string(),
            "A terrible name for a pizza restaurant".to_string(),
            "The least inspiring motivational quote".to_string(),
            "An awful superpower to have".to_string(),
            "The worst possible slogan for a hospital".to_string(),
            "A terrible WiFi password".to_string(),
            "What clouds are actually made of".to_string(),
            "A rejected Disney movie title".to_string(),
            "The secret ingredient in school cafeteria food".to_string(),
            "A bad name for a pet goldfish".to_string(),
            "The most boring way to spend a Saturday".to_string(),
            "What dogs actually think about".to_string(),
            "What's a bad slogan for a chain restraunt?".to_string()
        ]
    }
}