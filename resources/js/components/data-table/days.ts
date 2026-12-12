// A day as `YYYY-MM-DD`, in the query or a form, is that day where the browser is, not midnight in London...
export function fromIso(value: unknown): Date | undefined {
    const match = typeof value === 'string' ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(value) : null;

    return match ? new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3])) : undefined;
}

export function toIso(day: Date): string {
    const pad = (part: number) => String(part).padStart(2, '0');

    return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}
