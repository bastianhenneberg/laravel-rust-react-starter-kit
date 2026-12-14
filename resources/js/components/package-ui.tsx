import { AppLogoIcon } from '@/components/app-logo-icon';
import { DataTable } from '@/components/data-table/data-table';
import { DataTableDate, DataTableSearch, DataTableSelect } from '@/components/data-table/filters';
import { AuditUi } from '@/vendor/audit/ui';
import { AuthenticationUi } from '@/vendor/authentication/ui';
import { type McpTableProps, McpAccessUi } from '@/vendor/mcp-access/ui';
import { MonitorUi } from '@/vendor/monitor/ui';
import { OAuthUi } from '@/vendor/oauth/ui';
import { PermissionsUi } from '@/vendor/permissions/ui';
import { type TenantsTableProps, TenantsUi } from '@/vendor/tenants/ui';
import { type ReactNode } from 'react';

// The packages hand over their filters as data, so they look like the filters of every other list.
function McpTable<T extends object>({ filters, ...table }: McpTableProps<T>) {
    return (
        <DataTable
            {...table}
            filters={filters?.map((filter) =>
                filter.kind === 'date' ? (
                    <DataTableDate key={filter.name} name={filter.name} label={filter.label} />
                ) : (
                    <DataTableSelect
                        key={filter.name}
                        name={filter.name}
                        label={filter.label}
                        options={filter.options}
                        clears={filter.clears}
                    />
                ),
            )}
        />
    );
}

// The console's lists search as well.
function TenantsTable<T extends object>({ filters, ...table }: TenantsTableProps<T>) {
    return (
        <DataTable
            {...table}
            filters={filters?.map((filter) =>
                filter.kind === 'search' ? (
                    <DataTableSearch key="search" label={filter.label} />
                ) : (
                    <DataTableSelect
                        key={filter.name}
                        name={filter.name}
                        label={filter.label}
                        options={filter.options}
                        clears={filter.clears}
                    />
                ),
            )}
        />
    );
}

/**
 * Hands the application's table and logo to the packages' pages and components, so their lists look like all of its
 * lists and the sign-in pages carry its logo.
 */
export default function PackageUi({ children }: { children: ReactNode }) {
    return (
        <AuthenticationUi DataTable={DataTable} Logo={AppLogoIcon}>
            <PermissionsUi DataTable={DataTable}>
                <McpAccessUi DataTable={McpTable}>
                    <MonitorUi DataTable={McpTable}>
                        <AuditUi DataTable={McpTable}>
                            <OAuthUi DataTable={DataTable} Logo={AppLogoIcon}>
                                <TenantsUi DataTable={TenantsTable}>{children}</TenantsUi>
                            </OAuthUi>
                        </AuditUi>
                    </MonitorUi>
                </McpAccessUi>
            </PermissionsUi>
        </AuthenticationUi>
    );
}
