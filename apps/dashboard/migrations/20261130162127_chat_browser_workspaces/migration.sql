CREATE TABLE "mira_browser_workspaces" (
	"conversation_id" uuid,
	"host_binding" text,
	"tabs" jsonb NOT NULL,
	CONSTRAINT "mira_browser_workspaces_pkey" PRIMARY KEY("conversation_id","host_binding")
);
--> statement-breakpoint
ALTER TABLE "mira_browser_access" ADD COLUMN "conversation_id" uuid;--> statement-breakpoint
UPDATE mira_browser_access AS g SET conversation_id=r.conversation_id FROM mira_runs AS r WHERE r.id=g.run_id AND g.owner=r.owner;--> statement-breakpoint
ALTER TABLE mira_browser_access ALTER COLUMN conversation_id SET NOT NULL;--> statement-breakpoint
ALTER TABLE "mira_browser_access" ADD COLUMN "slept" boolean DEFAULT false NOT NULL;--> statement-breakpoint
ALTER TABLE "mira_tool_receipts" ADD COLUMN "file_change" jsonb;--> statement-breakpoint
ALTER TABLE "mira_runs" DROP COLUMN "browser_resume";--> statement-breakpoint
ALTER TABLE "mira_browser_access" ALTER COLUMN "run_id" DROP NOT NULL;--> statement-breakpoint
ALTER TABLE "mira_browser_access" ALTER COLUMN "run_lease" DROP NOT NULL;--> statement-breakpoint
ALTER TABLE "mira_browser_access" ADD CONSTRAINT "mira_browser_access_conversation_id_mira_conversations_id_fkey" FOREIGN KEY ("conversation_id") REFERENCES "mira_conversations"("id");--> statement-breakpoint
ALTER TABLE "mira_browser_workspaces" ADD CONSTRAINT "mira_browser_workspaces_qmtXTrhdV0d0_fkey" FOREIGN KEY ("conversation_id") REFERENCES "mira_conversations"("id");