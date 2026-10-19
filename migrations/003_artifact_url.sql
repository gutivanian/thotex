-- ThoTeX — Cloudinary CDN URL for build artifacts.
-- `artifact_path` keeps the local filesystem path (fallback); `artifact_url`
-- holds the Cloudinary secure_url when the upload succeeds.
alter table builds add column if not exists artifact_url text;
