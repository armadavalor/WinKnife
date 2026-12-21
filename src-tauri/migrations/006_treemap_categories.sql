-- Bytes per file category below each cached folder, so the disk map can colour
-- a folder by what fills it and list sizes per category (video, images, ...).
-- Comma-separated in `treemap::Category::index` order; '' for rows cached
-- before this column existed, which the map reads as "no breakdown".
ALTER TABLE treemap_dir ADD COLUMN category_bytes TEXT NOT NULL DEFAULT '';
