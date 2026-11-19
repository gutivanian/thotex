-- Live editing: the Yjs state of each file's document, so a restarted
-- collab server resumes the same document instead of seeding a new one
-- (a browser that kept the old one would merge both and double the text).
CREATE TABLE IF NOT EXISTS collab_states (
    file_id uuid PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    state bytea NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
