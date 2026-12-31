import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { MiraProposal } from "@homelab/contracts/mira";
import { Button, ErrorNotice, Notice, Textarea } from "@homelab/ui";
import { Check, ChevronLeft, ChevronRight, List, PenLine, Reply } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import type { CallCardState } from "./call/callReply";

/**
 * Collect one answer at a time while preserving drafts during navigation. The answers go
 * back to the agent whose turn asked, or to Mira.
 * @returns Immediate choice actions and a right-aligned send action for free text.
 */
export function QuestionReview({
    proposal,
    spoken,
}: {
    readonly proposal: MiraProposal;
    readonly spoken?: CallCardState | undefined;
}) {
    const [index, setIndex] = useState(spoken?.answers.size ?? 0);
    const [answers, setAnswers] = useState(
        () => new Map<string, string>(spoken?.answers)
    );
    const [writing, setWriting] = useState(false);
    const legend = useRef<HTMLLegendElement>(null);
    const field = useRef<HTMLTextAreaElement>(null);
    const submitting = useRef(false);
    const touched = useRef(false);
    const manual = spoken?.manual;
    // Chat can receive the request just before the call poll catches up.
    // Never let speech replace an answer that is already being typed.
    useLayoutEffect(() => {
        if (touched.current) manual?.();
    }, [manual]);
    const byHand = () => {
        touched.current = true;
        return manual?.() ?? true;
    };
    const answer = useOperation((values: Record<string, string>) =>
        api.mira.proposals.answer.mutate({
            id: proposal.id,
            inputHash: proposal.inputHash,
            answers: values,
            ...(spoken?.answers.size ? { call: spoken.call } : {}),
        })
    );
    const request = proposal.input;
    if (!checkProposalQuestionsInput(request))
        return (
            <ErrorNotice
                error={
                    new Error(
                        "This question could not be loaded. Refresh the conversation."
                    )
                }
            />
        );
    if (answer.isSuccess) return <Notice tone="positive">Response sent.</Notice>;
    const questions = request.questions;
    const question = questions[index]!;
    const options = (question.options ?? []).map((option) => option.trim());
    const hasNext = index < questions.length - 1;
    const value = answers.get(question.id) ?? "";
    const custom = options.length === 0 || writing;
    const OptionIcon = hasNext ? ChevronRight : Reply;
    function showQuestion(next: number) {
        const entry = questions[next]!;
        const previous = answers.get(entry.id);
        setIndex(next);
        setWriting(
            Boolean(
                previous && !entry.options?.some((option) => option.trim() === previous)
            )
        );
        if (answer.error) answer.reset();
        requestAnimationFrame(() => legend.current?.focus());
    }
    const advance = async (value: string) => {
        if (!value.trim() || submitting.current) return;
        const next = new Map(answers).set(question.id, value);
        setAnswers(next);
        if (hasNext) {
            showQuestion(index + 1);
            return;
        }
        submitting.current = true;
        try {
            await answer.mutateAsync(Object.fromEntries(next));
        } catch {
            // Keep the exact answers available for an explicit retry.
            submitting.current = false;
            setWriting(true);
            requestAnimationFrame(() => {
                if (document.activeElement === document.body) field.current?.focus();
            });
        }
    };
    return (
        <section
            aria-label={`Answer ${proposal.agent ?? MIRA.name}`}
            onClickCapture={(event) => {
                if (
                    event.target instanceof Element &&
                    event.target.closest("button,input,textarea") &&
                    !byHand()
                )
                    event.stopPropagation();
            }}
            onInputCapture={byHand}
            onKeyDownCapture={(event) => {
                if (
                    event.repeat &&
                    event.key === "Enter" &&
                    event.target instanceof HTMLButtonElement
                )
                    event.preventDefault();
            }}
        >
            {request.findings && (
                <p className="mb-2 text-sm wrap-anywhere whitespace-pre-line text-primary-300">
                    {request.findings}
                </p>
            )}
            {questions.length > 1 && (
                <p className="mb-1 text-xs text-primary-400" aria-live="polite">
                    Question {index + 1} of {questions.length}
                </p>
            )}
            <fieldset disabled={answer.isPending} className="min-w-0 space-y-2">
                <legend
                    ref={legend}
                    tabIndex={-1}
                    className="mb-2 rounded text-sm font-medium wrap-anywhere text-primary-100 focus-visible:outline-2 focus-visible:outline-accent-300"
                >
                    {question.title.trim()}
                </legend>
                {!custom && (
                    <div className="grid gap-1.5">
                        {options.map((option, optionIndex) => (
                            <Button
                                key={optionIndex}
                                size="sm"
                                variant="secondary"
                                className="group/option h-auto min-h-10 justify-start rounded-xl px-2.5 text-left wrap-anywhere whitespace-normal hover:bg-accent-400/12 hover:ring-accent-400/40 pointer-coarse:min-h-11"
                                onClick={(event) => {
                                    // The next question reuses this button. A double click is one answer.
                                    if (event.detail < 2) void advance(option);
                                }}
                            >
                                <span
                                    aria-hidden={value !== option}
                                    className="grid size-5 shrink-0 place-items-center rounded-md bg-black/30 text-xs text-primary-300 tabular-nums"
                                >
                                    {value === option ? (
                                        <Check
                                            size={13}
                                            className="text-accent-300"
                                            aria-label="Previous answer"
                                        />
                                    ) : (
                                        optionIndex + 1
                                    )}
                                </span>
                                <span className="min-w-0 flex-1">{option}</span>
                                <OptionIcon
                                    size={14}
                                    aria-hidden="true"
                                    className="shrink-0 text-primary-400 group-hover/option:text-accent-300"
                                />
                            </Button>
                        ))}
                    </div>
                )}
                {custom && (
                    <label
                        htmlFor={`answer-${proposal.id}-${question.id}`}
                        className="block text-sm text-primary-300"
                    >
                        <span className="sr-only">Your answer</span>
                        <Textarea
                            ref={field}
                            id={`answer-${proposal.id}-${question.id}`}
                            value={value}
                            maxLength={4000}
                            rows={1}
                            className="min-h-11"
                            placeholder="Type your own answer"
                            onKeyDown={(event) => {
                                if (
                                    event.key === "Enter" &&
                                    !event.shiftKey &&
                                    !event.altKey &&
                                    !event.nativeEvent.isComposing &&
                                    globalThis.matchMedia("(pointer: fine)").matches
                                ) {
                                    event.preventDefault();
                                    if (!event.repeat) void advance(value);
                                }
                            }}
                            onChange={(event) =>
                                setAnswers(
                                    new Map(answers).set(question.id, event.target.value)
                                )
                            }
                        />
                    </label>
                )}
            </fieldset>
            {answer.error && (
                <div className="mt-2">
                    <ErrorNotice error={answer.error} />
                </div>
            )}
            <div className="mt-2 flex flex-wrap items-center justify-end gap-1.5">
                {questions.length > 1 && index > 0 && (
                    <Button
                        icon={ChevronLeft}
                        size="sm"
                        variant="secondary"
                        aria-label="Previous question"
                        className="min-w-11 px-2"
                        disabled={answer.isPending}
                        onClick={() => showQuestion(index - 1)}
                    >
                        <span className="sr-only @min-[24rem]/attention:not-sr-only">
                            Previous
                        </span>
                    </Button>
                )}
                {options.length > 0 && (
                    <Button
                        size="sm"
                        variant="ghost"
                        icon={custom ? List : PenLine}
                        className="me-auto px-2 text-accent-300"
                        disabled={answer.isPending}
                        onClick={() => {
                            if (answer.error) answer.reset();
                            setWriting(!custom);
                            requestAnimationFrame(() =>
                                (custom ? legend : field).current?.focus()
                            );
                        }}
                    >
                        {custom ? "Choices" : "Write an answer"}
                    </Button>
                )}
                {custom && (
                    <Button
                        icon={OptionIcon}
                        size="sm"
                        busy={answer.isPending}
                        disabled={!value.trim()}
                        onClick={(event) => {
                            if (event.detail < 2) void advance(value);
                        }}
                    >
                        {hasNext ? "Next" : "Send answer"}
                    </Button>
                )}
            </div>
        </section>
    );
}
