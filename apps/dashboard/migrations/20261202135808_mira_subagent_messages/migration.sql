CREATE TABLE "mira_subagent_messages" (
	"id" uuid PRIMARY KEY,
	"agent_id" uuid NOT NULL,
	"provider_turn" text NOT NULL,
	"provider_item" text NOT NULL,
	"position" integer DEFAULT 2147483647 NOT NULL,
	"role" text NOT NULL,
	"content" text NOT NULL
);
--> statement-breakpoint
ALTER TABLE "mira_subagents" ADD COLUMN "effort" text;--> statement-breakpoint
CREATE UNIQUE INDEX "mira_subagent_message_source" ON "mira_subagent_messages" ("agent_id","provider_turn","provider_item");--> statement-breakpoint
CREATE INDEX "mira_subagent_message_order" ON "mira_subagent_messages" ("agent_id","provider_turn","position","id");--> statement-breakpoint
ALTER TABLE "mira_subagent_messages" ADD CONSTRAINT "mira_subagent_messages_agent_id_mira_subagents_id_fkey" FOREIGN KEY ("agent_id") REFERENCES "mira_subagents"("id") ON DELETE CASCADE;