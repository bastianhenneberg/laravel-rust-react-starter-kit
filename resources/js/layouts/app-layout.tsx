import { AppSidebar } from '@/components/app-sidebar';
import { AppSidebarHeader } from '@/components/app-sidebar-header';
import { SidebarInset, SidebarProvider } from '@/components/ui/sidebar';
import { type BreadcrumbItem } from '@/types';
import { cn } from 'cn';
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
    const { sidebar_open, modules } = usePage().props;
    const bar = moduleBar && modules.length > 0 ? moduleBar(modules) : null;

    return (
        <SidebarProvider defaultOpen={sidebar_open}>
            <AppSidebar />
            <SidebarInset className="overflow-x-hidden">
                <AppSidebarHeader breadcrumbs={breadcrumbs} />
                {/* On phones the module bar floats bottom left, so the page keeps room for it below its last button... */}
                <div
                    className={cn(
                        'flex flex-1 flex-col gap-6 p-4 md:p-6',
                        bar && 'pb-[calc(--spacing(20)+env(safe-area-inset-bottom))] md:pb-6',
                    )}
                >
                    {children}
                </div>
            </SidebarInset>
            {bar}
        </SidebarProvider>
    );
}
