-- Step 1: Rename column
ALTER TABLE roles RENAME COLUMN tool_whitelist TO tools;

-- Step 2: Convert from string[] to [{name, auto_run}] format
-- Old: ["fs.read_file", "fs.list_dir"]
-- New: [{"name": "fs.read_file", "auto_run": true}, {"name": "fs.list_dir", "auto_run": true}]
UPDATE roles
SET tools = (
    SELECT jsonb_agg(
        jsonb_build_object('name', elem::text, 'auto_run', true)
    )
    FROM jsonb_array_elements(tools) AS elem
)
WHERE tools IS NOT NULL
  AND jsonb_array_length(tools) > 0
  AND jsonb_typeof(tools->0) = 'string';
