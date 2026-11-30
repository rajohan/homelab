ALTER TABLE "mira_browser_access" ADD COLUMN "download_origin" text;--> statement-breakpoint
ALTER TABLE "mira_browser_access" ADD COLUMN "download_approval" uuid;--> statement-breakpoint
ALTER TABLE "mira_browser_commands" DROP CONSTRAINT "mira_browser_commands_method", ADD CONSTRAINT "mira_browser_commands_method" CHECK ("method" IN ('observe','navigate','act','tabs','save_attachment'));