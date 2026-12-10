import { AppSidebar } from '@/components/app-sidebar';
import { AppSidebarHeader } from '@/components/app-sidebar-header';
import { SidebarInset, SidebarProvider } from '@/components/ui/sidebar';
import { TooltipProvider } from '@/components/ui/tooltip';
import { type BreadcrumbItem } from '@/types';
import { usePage } from '@inertiajs/react';
import { type ReactNode } from 'react';

import { moduleBar } from './module-bar';

export default function AppLayout({
    children,
    breadcrumbs = [],
}: {
    children: ReactNode;
    breadcrumbs?: BreadcrumbItem[];
}) {
    const { sidebar_open, module_links } = usePage().props;
    const bar = moduleBar && module_links.length > 0 ? moduleBar(module_links) : null;

    return (
        // shadcn's sidebar no longer brings the provider its collapsed-menu tooltips need.
        <TooltipProvider>
            <SidebarProvider defaultOpen={sidebar_open}>
                <AppSidebar />
                <SidebarInset className="overflow-x-hidden">
                    <AppSidebarHeader breadcrumbs={breadcrumbs}>{bar}</AppSidebarHeader>
                    <div className="flex flex-1 flex-col gap-6 p-4 md:p-6">{children}</div>
                </SidebarInset>
            </SidebarProvider>
        </TooltipProvider>
    );
}
