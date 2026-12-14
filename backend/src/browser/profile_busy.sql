-- A closed conversation can still be saving the profile on its browser host.
EXISTS (
    SELECT FROM mira_browser_access a
    LEFT JOIN mira_browser_processes b ON b.access_id=a.id
    WHERE a.profile_id=p.id AND (a.state<>'closed' OR b.state<>'removed')
)
