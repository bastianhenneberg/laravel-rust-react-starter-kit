import { CalendarIcon } from 'lucide-react';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';

import { Button } from '../ui/button';
import { Field, FieldLabel } from '../ui/field';
import { Input } from '../ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '../ui/popover';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../ui/select';
import { useDataTable } from './data-table';
import { useDataTableLanguage, useDataTableText } from './i18n';

const ALL = 'all';

// Most tables filter by no day at all; theirs shouldn't carry a calendar...
const DayPicker = lazy(() => import('./day-picker'));

/** Narrows the list to one of `options`, or shows all of them. */
export function DataTableSelect({
    name,
    label,
    options,
    clears = [],
}: {
    /** The query parameter, as the server reads it. */
    name: string;
    label: string;
    options: { value: string | number; label: string }[];
    /** Filters that only make sense within this one's choice, such as a token of the chosen account. */
    clears?: string[];
}) {
    const { query, visit } = useDataTable();
    const text = useDataTableText();
    const value = query[name] ?? null;
    const id = `filter-${name}`;

    return (
        <Field className="min-w-0 sm:w-56">
            <FieldLabel htmlFor={id}>{label}</FieldLabel>
            <Select
                value={value === null ? ALL : String(value)}
                onValueChange={(chosen) =>
                    visit({
                        ...Object.fromEntries(clears.map((cleared) => [cleared, null])),
                        [name]: chosen === ALL ? null : chosen,
                    })
                }
            >
                <SelectTrigger id={id}>
                    <SelectValue />
                </SelectTrigger>
                <SelectContent>
                    <SelectItem value={ALL}>{text('data_table.all')}</SelectItem>
                    {options.map((option) => (
                        <SelectItem key={option.value} value={String(option.value)}>
                            {option.label}
                        </SelectItem>
                    ))}
                </SelectContent>
            </Select>
        </Field>
    );
}

/** Narrows the list by a day, such as the first or last day of a period, in the app's language rather than the
 * browser's, as a native date field would show it. */
export function DataTableDate({ name, label }: { name: string; label: string }) {
    const { query, visit } = useDataTable();
    const text = useDataTableText();
    const language = useDataTableLanguage();
    const [open, setOpen] = useState(false);
    const day = fromIso(query[name]);
    const id = `filter-${name}`;

    const choose = (chosen: Date | undefined) => {
        setOpen(false);
        visit({ [name]: chosen ? toIso(chosen) : null });
    };

    return (
        <Field className="min-w-0 sm:w-44">
            <FieldLabel htmlFor={id}>{label}</FieldLabel>
            <Popover open={open} onOpenChange={setOpen}>
                <PopoverTrigger asChild>
                    <Button id={id} variant="outline" className="justify-between font-normal">
                        {day
                            ? new Intl.DateTimeFormat(language, { dateStyle: 'medium' }).format(day)
                            : text('data_table.any_day')}
                        <CalendarIcon className="text-muted-foreground" />
                    </Button>
                </PopoverTrigger>
                <PopoverContent className="w-auto overflow-hidden p-0" align="start">
                    <Suspense fallback={<div className="size-72" />}>
                        <DayPicker day={day} language={language} onSelect={choose} />
                    </Suspense>
                    {day && (
                        <div className="border-t p-2">
                            <Button variant="ghost" size="sm" className="w-full" onClick={() => choose(undefined)}>
                                {text('data_table.clear_day')}
                            </Button>
                        </div>
                    )}
                </PopoverContent>
            </Popover>
        </Field>
    );
}

// The query names a day as `YYYY-MM-DD`, which is that day where the browser is, not midnight in London...
function fromIso(value: unknown): Date | undefined {
    const match = typeof value === 'string' ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(value) : null;

    return match ? new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3])) : undefined;
}

function toIso(day: Date): string {
    const pad = (part: number) => String(part).padStart(2, '0');

    return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

/** Searches as one types, asking the server once the typing pauses. */
export function DataTableSearch({ name = 'search', label }: { name?: string; label?: string }) {
    const { query, visit } = useDataTable();
    const text = useDataTableText();
    const given = String(query[name] ?? '');
    const [typed, setTyped] = useState(given);
    const [lastGiven, setLastGiven] = useState(given);
    const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);
    const searching = useRef(false);
    const id = `filter-${name}`;

    // A search the server answered, or a reset, shows up in the field...
    if (given !== lastGiven) {
        setLastGiven(given);
        setTyped(given);
    }
    useEffect(() => () => clearTimeout(waiting.current), []);

    const type = (value: string) => {
        setTyped(value);
        clearTimeout(waiting.current);
        // Typing letter by letter would fill the history with every step: the first step of a search adds an entry,
        // so Back returns to the list before it, and the following ones replace it...
        waiting.current = setTimeout(() => {
            visit({ [name]: value.trim() }, { replace: searching.current });
            searching.current = true;
        }, 300);
    };

    return (
        <Field className="col-span-2 min-w-0 sm:w-64">
            <FieldLabel htmlFor={id}>{label ?? text('data_table.search')}</FieldLabel>
            <Input
                id={id}
                type="search"
                value={typed}
                onChange={(event) => type(event.target.value)}
                onBlur={() => (searching.current = false)}
            />
        </Field>
    );
}
