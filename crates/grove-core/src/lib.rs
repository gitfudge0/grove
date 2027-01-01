//! Grove's domain layer (git worktrees, tmux, storage, themes, agents, self-upgrade); no UI-framework dependency, so the GUI/domain boundary is compiler-enforced.

pub mod account_usage;
pub mod activity;
mod activity_mcp;
pub mod agent;
mod agent_guidance;
pub mod app_theme;
pub mod artifacts;
pub mod attention;
pub mod change_artifacts;
pub mod change_description;
pub mod change_description_store;
pub mod change_review;
pub mod checkout_git;
pub mod checkout_pr;
pub mod checkpoint;
mod child_process;
pub mod claude;
pub mod claude_agents;
mod claude_transcript;
pub mod codex;
pub mod commit_agent;
pub mod composer_catalog;
pub mod contributions;
pub mod controls;
pub mod describe_skill;
pub mod diff;
pub mod elicitation;
pub mod env_path;
pub mod error;
pub mod git;
pub mod highlight;
pub mod history;
pub mod identity;
pub mod interaction;
pub mod issues;
pub mod latest;
mod model_catalog;
pub mod multi_root;
pub mod next_reply;
pub mod previews;
pub mod prompts;
pub mod provider;
mod provider_diagnostics;
mod provider_ownership;
pub mod provider_updates;
pub mod release_highlights;
pub mod render_rows;
mod reports;
pub mod review_brief;
pub mod review_skill;
pub mod rich_plan;
pub mod session_meta;
pub mod session_title;
pub mod side_chat;
pub mod storage;
pub mod tasks;
pub mod theme;
pub mod theme_file;
pub mod tmux;
pub mod upgrade;

mod transcript_items;

pub mod change_result_store;
pub mod conversation_result;

pub mod connections;

mod headless_capture;
pub mod visual_preview;
pub mod visuals;
mod visuals_mcp;

pub mod workflow_document;
