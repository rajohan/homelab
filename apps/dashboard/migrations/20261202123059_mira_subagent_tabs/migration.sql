CREATE TABLE "mira_subagents" (
	"id" uuid PRIMARY KEY,
	"run_id" uuid NOT NULL,
	"thread_id" uuid NOT NULL,
	"name" text NOT NULL,
	"model" text,
	"state" text NOT NULL,
	"assignment" text,
	"reply" text,
	"updated_at" timestamp with time zone DEFAULT now() NOT NULL
);
--> statement-breakpoint
ALTER TABLE "mira_tool_receipts" ADD COLUMN "agent_thread_id" uuid;--> statement-breakpoint
CREATE UNIQUE INDEX "mira_subagents_run_thread" ON "mira_subagents" ("run_id","thread_id");--> statement-breakpoint
ALTER TABLE "mira_subagents" ADD CONSTRAINT "mira_subagents_run_id_mira_runs_id_fkey" FOREIGN KEY ("run_id") REFERENCES "mira_runs"("id") ON DELETE CASCADE;