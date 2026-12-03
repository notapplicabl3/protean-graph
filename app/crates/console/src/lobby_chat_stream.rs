//! The streamed reply and the actions on a turn (S24 to
//! S28, S35, S38 to S43, as later rulings change them: no Stop). With the capability
//! `chat_stream` a question goes through `LobbyClient::chat_stream`, and the driver gives each line
//! as a `ChatStreamEvent` (`stream_events`). Each event goes through the lobby's one `apply`: a
//! `delta` adds to the text so far, `done` and `failed` end the phase as the plain answer does,
//! and a stream with no last line keeps its text with the cut words and Try again. In every case
//! the transcript is read again, because the lobby writes the turn. With `chat_web`, a `tool` line
//! while the reply has no text gives the waiting row the words of what the seat does.
//!
//! Ask again sends the newest reply's question as a new exchange, through the path of Try again
//! and Send's refusals: only the operator's press sends it. Edit gives the newest question's words
//! to the composer and changes no turn. Copy copies a reply's text as the seat wrote it.

use super::{
    CHAT_STREAM_CAPABILITY, CHAT_WEB_CAPABILITY, Chat, ChatOutcome, ChatPhase, ChatRefusal,
    SEAT_PREFIX,
};
use crate::attach::{Composer, DraftEvent};
use crate::chat_key::ChatKey;
use crate::controls::PressId;
use crate::lobby::{Lobby, LobbyEffect, LobbyStep};
use crate::models::ChatTurn;
use crate::models::chat::{ChatAnswer, ChatFailed, ChatLine, SEAT, ToolCall};
use crate::record::chat::{NO_LAST_LINE, copy_text, cut_off, tool_status};
use crate::wire::{BrainError, ChatStream};

/// What the lobby driver reports while a reply streams.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatStreamEvent {
    /// One `delta` line: the next characters of the reply.
    Delta {
        id: PressId,
        key: ChatKey,
        text: String,
    },
    /// One `restart` line: the seat started a new message, so the text so far goes.
    Restart { id: PressId, key: ChatKey },
    /// One `tool` line: the seat calls a tool before its reply has text (`chat_web`).
    Tool {
        id: PressId,
        key: ChatKey,
        call: ToolCall,
    },
    /// The stream ended: its last line, a cut, or the lobby's refusal before the call.
    Ended {
        id: PressId,
        key: ChatKey,
        end: Result<StreamEnd, BrainError>,
    },
}

/// How a stream that started ended.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEnd {
    /// `done`: the body of the plain call. Its reply replaces the deltas.
    Done(ChatAnswer),
    /// `failed`: the call gave no answer, and why.
    Failed(ChatFailed),
    /// No last line came: the connection broke, and why.
    Cut(String),
}

/// The driver's half: each line of `stream` as an event, in order, and then one `Ended`. A stream
/// that ends, or fails, before its last line is a cut; a refusal before the call is its error.
pub fn stream_events(
    stream: Result<ChatStream, BrainError>,
    id: PressId,
    key: &ChatKey,
    mut send: impl FnMut(ChatStreamEvent),
) {
    let ended = |end| ChatStreamEvent::Ended {
        id,
        key: key.clone(),
        end,
    };
    let lines = match stream {
        Ok(lines) => lines,
        Err(error) => return send(ended(Err(error))),
    };
    for line in lines {
        match line {
            Ok(ChatLine::Delta(text)) => send(ChatStreamEvent::Delta {
                id,
                key: key.clone(),
                text,
            }),
            Ok(ChatLine::Restart) => send(ChatStreamEvent::Restart {
                id,
                key: key.clone(),
            }),
            Ok(ChatLine::Tool(call)) => send(ChatStreamEvent::Tool {
                id,
                key: key.clone(),
                call,
            }),
            Ok(ChatLine::Done(answer)) => return send(ended(Ok(StreamEnd::Done(answer)))),
            Ok(ChatLine::Failed(failed)) => return send(ended(Ok(StreamEnd::Failed(failed)))),
            Ok(ChatLine::Other(_)) => {}
            Err(BrainError::Transport(why)) => return send(ended(Ok(StreamEnd::Cut(why)))),
            Err(other) => return send(ended(Ok(StreamEnd::Cut(other.to_string())))),
        }
    }
    send(ended(Ok(StreamEnd::Cut(NO_LAST_LINE.to_string()))))
}

/// The seat's turn while its reply streams, or after a cut: the text so far, with no time yet.
pub(super) fn seat_turn(text: &str) -> ChatTurn {
    ChatTurn {
        who: SEAT.to_string(),
        text: Some(text.to_string()),
        ..ChatTurn::default()
    }
}

impl Chat {
    /// How many turns `turns` gives, without a copy of them.
    pub fn turn_count(&self) -> usize {
        self.logged().len() + self.tail().len()
    }

    /// The turn at `index` of `turns`, without a copy of the others: a long transcript draws
    /// only the rows near the screen.
    pub fn turn(&self, index: usize) -> Option<ChatTurn> {
        let logged = self.logged();
        match logged.get(index) {
            Some(turn) => Some(turn.clone()),
            None => self.tail().into_iter().nth(index - logged.len()),
        }
    }

    /// The reply that streams now: where it sits in `turns`, and its text so far (S26, S28).
    pub fn streaming(&self) -> Option<(usize, &str)> {
        match &self.phase {
            ChatPhase::Streaming { reply, .. } => Some((self.turn_count() - 1, reply)),
            _ => None,
        }
    }

    /// What the seat does while its reply has no text: the words of its last tool call, in place
    /// of the waiting row's words (`chat_web`). The first delta ends it, as it ends the row.
    pub fn status(&self) -> Option<String> {
        match &self.phase {
            ChatPhase::Asking {
                tool: Some(call), ..
            } => Some(tool_status(call)),
            _ => None,
        }
    }

    /// The reply whose stream was cut: where it sits in `turns`, and the cut words (S35).
    pub fn cut(&self) -> Option<(usize, String)> {
        match &self.phase {
            ChatPhase::Cut { reason, .. } => Some((self.turn_count() - 1, cut_off(reason))),
            _ => None,
        }
    }

    /// The transcript holds the seat's turn for the cut question: its last turn is the seat's,
    /// right after the question. Then the transcript is the truth, and the cut words go.
    pub(super) fn cut_answered(&self) -> bool {
        let ChatPhase::Cut { text, .. } = &self.phase else {
            return false;
        };
        match self.logged() {
            [.., asked, answered] => {
                asked.is_operator()
                    && asked.text.as_deref() == Some(text.as_str())
                    && !answered.is_operator()
            }
            _ => false,
        }
    }

    /// Ask again (S42): the newest exchange's reply, when it has an answer and nothing streams:
    /// where it sits in `turns`, its question, and the files that the question named. A failed
    /// or cut reply has Try again in its place.
    pub fn ask_again(&self) -> Option<(usize, String, Vec<String>)> {
        if self.streaming().is_some() {
            return None;
        }
        let turns = self.turns();
        let at = turns.len().checked_sub(1)?;
        let reply = &turns[at];
        if reply.is_operator() || reply.failed() || self.cut().is_some() {
            return None;
        }
        let asked = turns[..at].iter().rev().find(|t| t.is_operator())?;
        let text = asked.text.clone().filter(|t| !t.trim().is_empty())?;
        Some((at, text, asked.files.clone()))
    }

    /// Edit (S43): the newest operator turn: where it sits in `turns`, and its words.
    pub fn edit(&self) -> Option<(usize, String)> {
        let turns = self.turns();
        let at = turns.iter().rposition(ChatTurn::is_operator)?;
        let text = turns[at].text.clone().filter(|t| !t.trim().is_empty())?;
        Some((at, text))
    }

    /// What Copy copies from the turn at `index`: a seat reply's text as the seat wrote it.
    pub fn copy_text(&self, index: usize) -> Option<String> {
        self.turn(index)
            .and_then(|turn| copy_text(&turn).map(str::to_string))
    }
}

impl Lobby {
    /// The files that a question carries: only a lobby that lists `chat_stream` reads `files`,
    /// so no other body carries them.
    pub(super) fn question_files(&self, files: Vec<String>) -> Vec<String> {
        if self.supports(CHAT_STREAM_CAPABILITY) {
            files
        } else {
            Vec::new()
        }
    }

    /// The request of a question: a stream when the lobby lists `chat_stream`, else the plain
    /// call.
    pub(super) fn question(
        &self,
        id: PressId,
        key: &ChatKey,
        text: &str,
        files: Vec<String>,
    ) -> LobbyEffect {
        let (key, text) = (key.clone(), text.to_string());
        if self.supports(CHAT_STREAM_CAPABILITY) {
            LobbyEffect::ChatStream {
                id,
                key,
                text,
                files,
            }
        } else {
            LobbyEffect::Chat {
                id,
                key,
                text,
                files,
            }
        }
    }

    /// Try again (R39, R40, S35): the question of the last seat turn when it failed or was cut,
    /// as a new exchange, through the same path and its refusals.
    pub fn retry_chat(&mut self, key: &ChatKey, now: f64) -> LobbyStep {
        let Some((at, text)) = self.chats.get(key).and_then(Chat::retry) else {
            return LobbyStep::NotSent("No failed question to try again.".to_string());
        };
        // The question goes again with the files that its turn named, not the draft's.
        let files = self.chats.get(key).map(Chat::turns).and_then(|turns| {
            let asked = turns[..at].iter().rev().find(|t| t.is_operator())?;
            Some(asked.files.clone())
        });
        self.ask(key, &text, files.unwrap_or_default(), false, now)
    }

    /// Why Try again cannot go now: Send's reasons for its question (R40).
    pub fn retry_refusal(&self, key: &ChatKey) -> Option<ChatRefusal> {
        let (_, text) = self.chats.get(key).and_then(Chat::retry)?;
        self.chat_refusal(key, &text)
    }

    /// Ask again (S42): the newest reply's question, again, as a new exchange with the files that
    /// it named, through the path of Try again. It spends: only the operator's press calls it.
    pub fn ask_again(&mut self, key: &ChatKey, now: f64) -> LobbyStep {
        let Some((_, text, files)) = self.chats.get(key).and_then(Chat::ask_again) else {
            return LobbyStep::NotSent("No reply to ask again.".to_string());
        };
        self.ask(key, &text, files, false, now)
    }

    /// Why Ask again cannot go now: Send's reasons for its question.
    pub fn ask_again_refusal(&self, key: &ChatKey) -> Option<ChatRefusal> {
        let (_, text, _) = self.chats.get(key).and_then(Chat::ask_again)?;
        self.chat_refusal(key, &text)
    }

    /// One event of a streamed reply, under the lobby's apply: each event names its own
    /// conversation, so it reaches only that thread. An event of a question that no longer waits
    /// changes nothing.
    pub(in crate::lobby) fn chat_streamed(&mut self, event: ChatStreamEvent) -> Vec<LobbyEffect> {
        match event {
            ChatStreamEvent::Delta { id, key, text } => {
                if text.is_empty() {
                    return Vec::new();
                }
                let chat = self.chat_mut(&key);
                match &mut chat.phase {
                    // The first delta ends the waiting row (S24).
                    ChatPhase::Asking {
                        id: sent,
                        text: asked,
                        files,
                        since,
                        ..
                    } if *sent == id => {
                        chat.phase = ChatPhase::Streaming {
                            id,
                            text: std::mem::take(asked),
                            files: std::mem::take(files),
                            since: *since,
                            reply: text,
                        };
                    }
                    ChatPhase::Streaming {
                        id: sent, reply, ..
                    } if *sent == id => reply.push_str(&text),
                    _ => {}
                }
                Vec::new()
            }
            ChatStreamEvent::Restart { id, key } => {
                if let ChatPhase::Streaming {
                    id: sent, reply, ..
                } = &mut self.chat_mut(&key).phase
                    && *sent == id
                {
                    reply.clear();
                }
                Vec::new()
            }
            ChatStreamEvent::Tool { id, key, call } => {
                // A lobby that does not list `chat_web` draws the chat of before: the line goes.
                if !self.supports(CHAT_WEB_CAPABILITY) {
                    return Vec::new();
                }
                let chat = self.chat_mut(&key);
                match &mut chat.phase {
                    ChatPhase::Asking { id: sent, tool, .. } if *sent == id => *tool = Some(call),
                    // After a restart the reply has no text: the waiting row shows again.
                    ChatPhase::Streaming {
                        id: sent,
                        text,
                        files,
                        since,
                        reply,
                    } if *sent == id && reply.is_empty() => {
                        chat.phase = ChatPhase::Asking {
                            id,
                            text: std::mem::take(text),
                            files: std::mem::take(files),
                            since: *since,
                            tool: Some(call),
                        };
                    }
                    _ => {}
                }
                Vec::new()
            }
            ChatStreamEvent::Ended { id, key, end } => match end {
                Ok(StreamEnd::Done(answer)) => self.chat_answered(id, key, Ok(answer)),
                Err(error) => self.chat_answered(id, key, Err(error)),
                Ok(StreamEnd::Failed(failed)) => self.stream_ended(id, key, |text, files, _| {
                    let reason = failed
                        .error
                        .strip_prefix(SEAT_PREFIX)
                        .unwrap_or(&failed.error);
                    let reply = ChatTurn {
                        who: SEAT.to_string(),
                        error: Some(reason.to_string()),
                        cost_usd: failed.cost_usd,
                        ..ChatTurn::default()
                    };
                    let spend = failed.chat_usd.map(|spent| (spent, failed.chat_max_usd));
                    (
                        ChatPhase::Reading {
                            text,
                            files,
                            reply,
                            spend,
                        },
                        ChatOutcome::Failed(failed.error.clone()),
                    )
                }),
                Ok(StreamEnd::Cut(reason)) => self.stream_ended(id, key, |text, files, reply| {
                    (
                        ChatPhase::Cut {
                            text,
                            files,
                            reply,
                            reason: reason.clone(),
                        },
                        ChatOutcome::Cut(reason.clone()),
                    )
                }),
            },
        }
    }

    /// A stream ended with no answer to show whole: `end` makes the phase from the question, its
    /// files and the text so far. The lobby wrote the question's turn, so the draft's files are
    /// taken, and the transcript is read again.
    fn stream_ended(
        &mut self,
        id: PressId,
        key: ChatKey,
        end: impl FnOnce(String, Vec<String>, String) -> (ChatPhase, ChatOutcome),
    ) -> Vec<LobbyEffect> {
        let chat = self.chat_mut(&key);
        let (text, files, reply) = match &chat.phase {
            ChatPhase::Asking {
                id: sent,
                text,
                files,
                ..
            } if *sent == id => (text.clone(), files.clone(), String::new()),
            ChatPhase::Streaming {
                id: sent,
                text,
                files,
                reply,
                ..
            } if *sent == id => (text.clone(), files.clone(), reply.clone()),
            _ => return Vec::new(),
        };
        let (phase, outcome) = end(text, files, reply);
        chat.phase = phase;
        chat.last = Some((id, outcome));
        self.draft_apply(
            &Composer::Chat(key.clone()),
            DraftEvent::Accepted { press: id },
        );
        let mut effects = self.read_chat(&key);
        effects.extend(self.renew_threads(&key.home));
        effects
    }
}

#[cfg(test)]
#[path = "lobby_chat_stream_tests.rs"]
mod tests;
