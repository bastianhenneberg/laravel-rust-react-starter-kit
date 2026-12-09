import { Breadcrumbs } from '@/components/breadcrumbs';
import { SuperAdminMenu } from '@/components/super-admin-menu';
import { SidebarTrigger } from '@/components/ui/sidebar';
import { type BreadcrumbItem } from '@/types';
import { type ReactNode } from 'react';

export function AppSidebarHeader({ breadcrumbs, children }: { breadcrumbs: BreadcrumbItem[]; children?: ReactNode }) {
    return (
        <header className="relative flex h-16 shrink-0 items-center gap-2 border-b border-sidebar-border/70 px-3 transition-[width,height] ease-linear group-has-data-[collapsible=icon]/sidebar-wrapper:h-12 md:px-4">
            <SidebarTrigger className="-ml-1" />
            <Breadcrumbs breadcrumbs={breadcrumbs} />
            <div className="ml-auto flex items-center gap-2">
                {children}
                <SuperAdminMenu />
            </div>
        </header>
    );
}
