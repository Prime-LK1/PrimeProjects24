-- Profile pictures: the image lives at <DATA_DIR>/avatars/<user id>.jpg;
-- avatar_version (time it was set) changes with every new picture, NULL = none.
ALTER TABLE users ADD COLUMN avatar_version INTEGER;
