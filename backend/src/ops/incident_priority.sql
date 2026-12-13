CASE WHEN state <> 'active' THEN 0
     WHEN severity = 'error' THEN 3
     WHEN severity = 'warning' THEN 2
     ELSE 1 END
