-- NULL until an admin orders the libraries: those sort last, by name.
ALTER TABLE libraries ADD COLUMN position integer CHECK (position >= 0);
