import type { Message } from "./view-api.ts";

export function receiptText(row: Message) {
  if (row.kind !== "ask_status") return;
  if (row.text === "declined") return "Teammate declined";
  if (row.text === "failed") return "Pigeon couldn’t answer";
}

export function followsQuestion(receipt: Message, question: Message) {
  return (
    question.mine &&
    question.kind === "human" &&
    !!question.target &&
    receipt.room === question.room &&
    receipt.author === question.target &&
    receipt.reply_to === question.id &&
    // A reply in person from the target answers the question too.
    (receipt.kind === "pigeon" || receipt.kind === "human" || !!receiptText(receipt))
  );
}

export function requestState(question: Message, rows: Message[], now: number) {
  if (!question.mine || question.kind !== "human" || !question.target) return;
  const answer = rows.find((row) => followsQuestion(row, question));
  if (answer) return answer.kind === "ask_status" ? receiptText(answer) : "Answered";
  // A recipient may have held this request in DND beyond the usual window.
  if (now - question.at >= 15 * 60) return "No reply yet";
  return question.delivered ? "Checking…" : "Queued";
}

export function visibleRows(rows: Message[]) {
  return rows.filter(
    (row) =>
      row.kind !== "ask_status" ||
      (!!receiptText(row) && !rows.some((question) => followsQuestion(row, question))),
  );
}
