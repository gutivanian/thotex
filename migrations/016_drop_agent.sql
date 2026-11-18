-- The Claude panel on the user's own Anthropic key was removed; drop its
-- tables where an earlier deploy created them.
DROP TABLE IF EXISTS agent_chats;
DROP TABLE IF EXISTS user_ai_keys;
