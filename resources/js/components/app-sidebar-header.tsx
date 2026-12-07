import { Breadcrumbs } from '@/components/breadcrumbs';
import { SuperAdminMenu } from '@/components/super-admin-menu';
import { SidebarTrigger } from '@/components/ui/sidebar';
import { type BreadcrumbItem } from '@/types';

export function AppSidebarHeader({ breadcrumbs }: { breadcrumbs: BreadcrumbItem[] }) {
    return (
        <header className="flex h-16 shrink-0 items-center gap-2 border-b border-sidebar-border/70 px-3 transition-[width,height] ease-linear group-has-data-[collapsible=icon]/sidebar-wrapper:h-12 md:px-4">
            <SidebarTrigger className="-ml-1" />
            <Breadcrumbs breadcrumbs={breadcrumbs} />
            <div className="ml-auto">
                <SuperAdminMenu />
            </div>
        </header>
    );
}
