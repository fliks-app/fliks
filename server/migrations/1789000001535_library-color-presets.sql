-- Library colors become the server accent presets; theme role names map to the closest one.
UPDATE "libraries" SET color = CASE color
    WHEN 'secondary' THEN 'pink'
    WHEN 'accent' THEN 'teal'
    WHEN 'info' THEN 'blue'
    WHEN 'success' THEN 'green'
    WHEN 'warning' THEN 'yellow'
    WHEN 'error' THEN 'red'
END
WHERE color IN ('secondary', 'accent', 'info', 'success', 'warning', 'error');
