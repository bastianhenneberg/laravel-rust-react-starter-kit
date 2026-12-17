import { type Pages } from '@/wayfinder/pages';
import { Link, router, usePage } from '@inertiajs/react';
import {
    type ColumnVisibilityState,
    columnVisibilityFeature,
    rowSortingFeature,
    type SortingState,
    tableFeatures,
    type Updater,
    useTable,
} from '@tanstack/react-table';
import { cn } from 'cn';
import { ArrowDown, ArrowUp, ArrowUpDown, Columns3 } from 'lucide-react';
import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from 'react';

import { Button } from '../ui/button';
import {
    DropdownMenu,
    DropdownMenuCheckboxItem,
    DropdownMenuContent,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../ui/dropdown-menu';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '../ui/table';
import { useTranslation } from '@/lib/i18n';

/** What the server read from the URL: filters, `sort`, `direction` and `page`. */
export type TableQuery = Record<string, string | number | null>;

export interface DataTableColumn<T> {
    /** Also the name the server sorts by. */
    id: string;
    header: string;
    cell: (row: T) => ReactNode;
    /** The server sorts by it; dates are best read newest first. */
    sortable?: boolean | 'desc-first';
    /** Whether the column menu may hide it. The first column never hides. */
    hideable?: boolean;
    /** Below this width the column is left out, so a phone shows what matters. */
    showFrom?: 'sm' | 'md' | 'lg' | '2xl';
    className?: string;
}

const SHOWN_FROM = {
    sm: 'hidden sm:table-cell',
    md: 'hidden md:table-cell',
    lg: 'hidden lg:table-cell',
    '2xl': 'hidden 2xl:table-cell',
};

// The keys of the URL that are not filters.
const NOT_FILTERS = new Set(['sort', 'direction', 'page']);

/** How a change of the query enters the browser's history. */
interface VisitOptions {
    /** Replaces the current entry instead of adding one, for a search while it is being typed. */
    replace?: boolean;
}

const DataTableContext = createContext<{
    query: TableQuery;
    visit: (changes: TableQuery, options?: VisitOptions) => void;
} | null>(null);

/** The link of a row: it covers the whole row, so any cell opens what the row stands for. */
export function DataTableRowLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <Link
            href={href}
            className="font-medium outline-none after:absolute after:inset-0 focus-visible:after:ring-[3px] focus-visible:after:ring-ring focus-visible:after:ring-inset"
        >
            {children}
        </Link>
    );
}

/** The query of the surrounding table and the way to change it, for its filters. */
export function useDataTable() {
    const context = useContext(DataTableContext);
    if (!context) {
        throw new Error('A data table filter belongs inside a DataTable.');
    }

    return context;
}

// Loads the page again with the query changed. Changing anything but the page starts at the first one again. Each
// sorting, filter and page is an entry of its own, so Back returns to it.
function useVisit(query: TableQuery) {
    const path = usePage().url.split('?')[0];

    return (changes: TableQuery, { replace = false }: VisitOptions = {}) => {
        const next = { ...query, ...('page' in changes ? {} : { page: null }), ...changes };
        router.get(
            path,
            Object.fromEntries(Object.entries(next).filter(([, value]) => value !== null && value !== '')),
            { preserveState: true, preserveScroll: true, replace },
        );
    };
}

function useLoading() {
    const [loading, setLoading] = useState(false);

    useEffect(() => {
        const started = router.on('start', () => setLoading(true));
        const finished = router.on('finish', () => setLoading(false));

        return () => {
            started();
            finished();
        };
    }, []);

    return loading;
}

function useStoredVisibility(id: string) {
    const key = `data-table:${id}:columns`;
    const [visibility, setVisibility] = useState<ColumnVisibilityState>(() => {
        try {
            return JSON.parse(localStorage.getItem(key) ?? '{}') as ColumnVisibilityState;
        } catch {
            return {};
        }
    });

    const change = (updater: Updater<ColumnVisibilityState>) =>
        setVisibility((current: ColumnVisibilityState) => {
            const next = typeof updater === 'function' ? updater(current) : updater;
            localStorage.setItem(key, JSON.stringify(next));

            return next;
        });

    return [visibility, change] as const;
}

const features = tableFeatures({ columnVisibilityFeature, rowSortingFeature });

/**
 * A list the server sorts, filters and pages: the state lives in the URL, so a filtered page can be bookmarked and
 * a large log stays fast. Without `query` and `pages` it is a plain list without a toolbar.
 */
export function DataTable<T extends object>({
    id,
    label,
    columns,
    rows,
    rowKey,
    empty,
    query,
    pages,
    filters,
    actions,
}: {
    /** Names the list, to remember which columns are shown. */
    id: string;
    /** Says what the list holds, for screen readers. */
    label: string;
    columns: DataTableColumn<T>[];
    rows: T[];
    rowKey: (row: T) => string | number;
    empty: string;
    query?: TableQuery;
    pages?: Pages;
    filters?: ReactNode;
    actions?: ReactNode;
}) {
    const { t } = useTranslation();
    const current = useMemo(() => query ?? {}, [query]);
    const visit = useVisit(current);
    const loading = useLoading();
    const [visibility, setVisibility] = useStoredVisibility(id);
    const byId = new Map(columns.map((column) => [column.id, column]));
    const sorting: SortingState =
        typeof current.sort === 'string' ? [{ id: current.sort, desc: current.direction === 'desc' }] : [];

    const table = useTable({
        features,
        data: rows,
        columns: columns.map((column, index) => ({
            id: column.id,
            header: column.header,
            accessorFn: (row: T) => row,
            enableSorting: query !== undefined && Boolean(column.sortable),
            sortDescFirst: column.sortable === 'desc-first',
            enableHiding: index > 0 && column.hideable !== false,
        })),
        getRowId: (row) => String(rowKey(row)),
        state: { sorting, columnVisibility: visibility },
        manualSorting: true,
        enableSortingRemoval: false,
        enableMultiSort: false,
        onSortingChange: (updater) => {
            const [next] = typeof updater === 'function' ? updater(sorting) : updater;
            if (next) {
                visit({ sort: next.id, direction: next.desc ? 'desc' : 'asc' });
            }
        },
        onColumnVisibilityChange: setVisibility,
    });

    const hideable = table.getAllLeafColumns().filter((column) => column.getCanHide());
    // Choosing among columns only pays off with a few of them.
    const choosable = query !== undefined && hideable.length > 1;
    const narrowed = Object.entries(current).some(([name, value]) => !NOT_FILTERS.has(name) && value !== null);
    const definition = (columnId: string) => byId.get(columnId);
    // A phone leaves all of these out by itself, so there the menu would change nothing.
    const onlyWider = hideable.every((column) => definition(column.id)?.showFrom);
    const responsive = (columnId: string) => {
        const from = definition(columnId)?.showFrom;

        return from ? SHOWN_FROM[from] : undefined;
    };

    return (
        <DataTableContext.Provider value={{ query: current, visit }}>
            <div className="flex min-w-0 flex-col gap-4">
                {(filters || actions || choosable) && (
                    <div
                        role="group"
                        aria-label={t('app.data_table.filters')}
                        className="grid grid-cols-2 items-end gap-3 sm:flex sm:flex-wrap"
                    >
                        {filters}
                        {narrowed && (
                            <Button
                                variant="ghost"
                                className="col-span-2"
                                onClick={() =>
                                    visit(
                                        Object.fromEntries(
                                            Object.keys(current)
                                                .filter((name) => !NOT_FILTERS.has(name))
                                                .map((name) => [name, null]),
                                        ),
                                    )
                                }
                            >
                                {t('app.data_table.reset')}
                            </Button>
                        )}
                        {actions}
                        {choosable && (
                            <DropdownMenu>
                                <DropdownMenuTrigger asChild>
                                    <Button
                                        variant="outline"
                                        className={cn('col-span-2 sm:ml-auto', onlyWider && 'max-sm:hidden')}
                                        aria-label={t('app.data_table.columns_label')}
                                    >
                                        <Columns3 />
                                        {t('app.data_table.columns')}
                                    </Button>
                                </DropdownMenuTrigger>
                                <DropdownMenuContent align="end">
                                    <DropdownMenuLabel>{t('app.data_table.columns_label')}</DropdownMenuLabel>
                                    <DropdownMenuSeparator />
                                    {hideable.map((column) => (
                                        <DropdownMenuCheckboxItem
                                            key={column.id}
                                            checked={column.getIsVisible()}
                                            onCheckedChange={(visible) => column.toggleVisibility(visible)}
                                            onSelect={(event) => event.preventDefault()}
                                        >
                                            {definition(column.id)?.header}
                                        </DropdownMenuCheckboxItem>
                                    ))}
                                </DropdownMenuContent>
                            </DropdownMenu>
                        )}
                    </div>
                )}

                <div className="min-w-0 rounded-xl border" aria-busy={loading}>
                    <Table aria-label={label}>
                        <TableHeader>
                            {table.getHeaderGroups().map((group) => (
                                <TableRow key={group.id} className="hover:bg-transparent">
                                    {group.headers.map((header) => {
                                        const column = definition(header.column.id);
                                        const sorted = header.column.getIsSorted();

                                        return (
                                            <TableHead
                                                key={header.id}
                                                aria-sort={
                                                    sorted ? (sorted === 'asc' ? 'ascending' : 'descending') : undefined
                                                }
                                                className={cn('px-4', responsive(header.column.id), column?.className)}
                                            >
                                                {header.column.getCanSort() ? (
                                                    <Button
                                                        variant="ghost"
                                                        size="sm"
                                                        className="-ml-3 h-8"
                                                        onClick={header.column.getToggleSortingHandler()}
                                                    >
                                                        {column?.header}
                                                        {sorted === 'asc' ? (
                                                            <ArrowUp aria-hidden />
                                                        ) : sorted === 'desc' ? (
                                                            <ArrowDown aria-hidden />
                                                        ) : (
                                                            <ArrowUpDown aria-hidden className="opacity-50" />
                                                        )}
                                                    </Button>
                                                ) : (
                                                    column?.header
                                                )}
                                            </TableHead>
                                        );
                                    })}
                                </TableRow>
                            ))}
                        </TableHeader>
                        <TableBody className={cn('transition-opacity', loading && 'opacity-60')}>
                            {table.getRowModel().rows.length === 0 ? (
                                <TableRow className="hover:bg-transparent">
                                    <TableCell
                                        colSpan={table.getVisibleLeafColumns().length}
                                        className="h-24 px-4 text-center whitespace-normal text-muted-foreground"
                                    >
                                        {empty}
                                    </TableCell>
                                </TableRow>
                            ) : (
                                table.getRowModel().rows.map((row) => (
                                    // Relative, so a link in a row may cover all of it.
                                    <TableRow key={row.id} className="relative">
                                        {row.getVisibleCells().map((cell) => (
                                            <TableCell
                                                key={cell.id}
                                                className={cn(
                                                    'px-4 py-3 whitespace-normal',
                                                    responsive(cell.column.id),
                                                    definition(cell.column.id)?.className,
                                                )}
                                            >
                                                {definition(cell.column.id)?.cell(row.original)}
                                            </TableCell>
                                        ))}
                                    </TableRow>
                                ))
                            )}
                        </TableBody>
                    </Table>
                    {loading && (
                        <span role="status" className="sr-only">
                            {t('app.data_table.loading')}
                        </span>
                    )}
                </div>

                {pages && <DataTablePagination pages={pages} />}
            </div>
        </DataTableContext.Provider>
    );
}

function DataTablePagination({ pages }: { pages: Pages }) {
    const { t, choice } = useTranslation();

    return (
        <nav aria-label={t('app.data_table.pages')} className="flex flex-wrap items-center justify-between gap-3">
            <span className="text-sm text-muted-foreground">
                {choice('app.data_table.total', pages.total)}
                {pages.last > 1 && ' · ' + t('app.data_table.page', { current: pages.current, last: pages.last })}
            </span>
            {pages.last > 1 && (
                <div className="flex gap-2">
                    {[
                        { href: pages.previous, name: t('app.data_table.previous') },
                        { href: pages.next, name: t('app.data_table.next') },
                    ].map(({ href, name }) => (
                        <Button key={name} variant="outline" size="sm" asChild={href !== null} disabled={href === null}>
                            {href ? (
                                <Link href={href} preserveScroll>
                                    {name}
                                </Link>
                            ) : (
                                name
                            )}
                        </Button>
                    ))}
                </div>
            )}
        </nav>
    );
}
