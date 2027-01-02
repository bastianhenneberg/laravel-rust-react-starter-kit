import { AppLogoIcon } from '@/components/app-logo-icon';
import { DataTable } from '@/components/data-table/data-table';
import { DataTableDate, DataTableSearch, DataTableSelect } from '@/components/data-table/filters';
import { AuditUi } from '@/vendor/audit/ui';
import { AuthenticationUi } from '@/vendor/authentication/ui';
import { type McpTableFilter, type McpTableProps, McpAccessUi } from '@/vendor/mcp-access/ui';
import { MonitorUi } from '@/vendor/monitor/ui';
import { OAuthUi } from '@/vendor/oauth/ui';
import { PermissionsUi } from '@/vendor/permissions/ui';
import { type TenantsTableFilter, TenantsUi } from '@/vendor/multi-tenant/ui';
import { type AuthenticationConfirmation } from '@/wayfinder/pages';
import { usePage } from '@inertiajs/react';
import { lazy, type ReactNode, Suspense } from 'react';

const ConfirmAccess = lazy(() =>
    import('@/vendor/authentication/components/ConfirmAccess').then((module) => ({ default: module.ConfirmAccess })),
);

// The packages hand over their filters as data, so they look like the filters of every other list.
type PackageTableProps<T> = Omit<McpTableProps<T>, 'filters'> & { filters?: (McpTableFilter | TenantsTableFilter)[] };

function PackageTable<T extends object>({ filters, ...table }: PackageTableProps<T>) {
    return <DataTable {...table} filters={filters?.map(packageFilter)} />;
}

function packageFilter(filter: McpTableFilter | TenantsTableFilter) {
    switch (filter.kind) {
        case 'date':
            return <DataTableDate key={filter.name} name={filter.name} label={filter.label} />;
        case 'search':
            return <DataTableSearch key="search" label={filter.label} />;
        case 'select':
            return (
                <DataTableSelect
                    key={filter.name}
                    name={filter.name}
                    label={filter.label}
                    options={filter.options}
                    clears={filter.clears}
                />
            );
    }
}

// The server shares `confirmation` with the page of the MCP switches (`share_confirmation`).
function Confirmation() {
    const { confirmation } = usePage<{ confirmation?: AuthenticationConfirmation }>().props;

    return <Suspense>{confirmation && <ConfirmAccess confirmation={confirmation} />}</Suspense>;
}

/**
 * Hands the application's table and logo to the packages' pages and components, so their lists look like all of its
 * lists and the sign-in pages carry its logo.
 */
export default function PackageUi({ children }: { children: ReactNode }) {
    return (
        <AuthenticationUi DataTable={DataTable} Logo={AppLogoIcon}>
            <PermissionsUi DataTable={DataTable}>
                <McpAccessUi DataTable={PackageTable} Confirmation={Confirmation}>
                    <MonitorUi DataTable={PackageTable}>
                        <AuditUi DataTable={PackageTable}>
                            <OAuthUi DataTable={DataTable} Logo={AppLogoIcon}>
                                <TenantsUi DataTable={PackageTable}>{children}</TenantsUi>
                            </OAuthUi>
                        </AuditUi>
                    </MonitorUi>
                </McpAccessUi>
            </PermissionsUi>
        </AuthenticationUi>
    );
}
