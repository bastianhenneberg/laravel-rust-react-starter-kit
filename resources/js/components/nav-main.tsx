import { isCurrent } from '@/lib/navigation';
import { NavIcon } from '@/components/nav-icon';
import {
    SidebarGroup,
    SidebarGroupLabel,
    SidebarMenu,
    SidebarMenuButton,
    SidebarMenuItem,
} from '@/components/ui/sidebar';
import { type NavItem } from '@/wayfinder/pages';
import { Link, usePage } from '@inertiajs/react';

export function NavMain({ items, label }: { items: NavItem[]; label?: string }) {
    const { url } = usePage();

    return (
        <SidebarGroup className="px-2 py-0">
            {label && <SidebarGroupLabel>{label}</SidebarGroupLabel>}
            <SidebarMenu>
                {items.map((item) => (
                    <SidebarMenuItem key={item.href}>
                        <SidebarMenuButton asChild isActive={isCurrent(url, item.href)} tooltip={item.title}>
                            <Link href={item.href} prefetch>
                                <NavIcon name={item.icon} />
                                <span>{item.title}</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                ))}
            </SidebarMenu>
        </SidebarGroup>
    );
}
