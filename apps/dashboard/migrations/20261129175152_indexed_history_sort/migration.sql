CREATE INDEX "job_runs_sort_label" ON "job_runs" (lower("label"),"id");--> statement-breakpoint
CREATE INDEX "job_runs_sort_state" ON "job_runs" ("state","id");--> statement-breakpoint
CREATE INDEX "job_runs_sort_size" ON "job_runs" ("resource_class","id");--> statement-breakpoint
CREATE INDEX "job_runs_sort_attempt" ON "job_runs" ("attempt","id");--> statement-breakpoint
CREATE INDEX "job_runs_sort_created" ON "job_runs" ("created_at","id");--> statement-breakpoint
CREATE INDEX "job_runs_sort_actor" ON "job_runs" (lower(CASE WHEN starts_with("requested_by", 'human:') THEN 'User: ' || substring("requested_by" FROM 7) ELSE "requested_by" END),"id");--> statement-breakpoint
CREATE INDEX "mira_runs_owner_created" ON "mira_runs" ("owner","created_at","id");--> statement-breakpoint
CREATE INDEX "mira_runs_owner_state" ON "mira_runs" ("owner","state","id");