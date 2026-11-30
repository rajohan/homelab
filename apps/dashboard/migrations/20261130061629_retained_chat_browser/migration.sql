ALTER TABLE "mira_browser_access" ADD COLUMN "retained" boolean DEFAULT false NOT NULL;--> statement-breakpoint
ALTER TABLE "mira_runs" ADD COLUMN "browser_resume" jsonb;