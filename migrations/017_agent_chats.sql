-- Claude panel: what the panel shows of the conversation with the user's
-- Claude Code, per user per project, and the Claude Code session to resume.
CREATE TABLE agent_chats (
    project_id uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    session_id text,
    messages text NOT NULL DEFAULT '[]',
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, user_id)
);
