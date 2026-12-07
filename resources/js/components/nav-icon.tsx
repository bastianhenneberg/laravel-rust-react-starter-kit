import {
    Activity,
    Bot,
    Briefcase,
    Contact,
    History,
    KeyRound,
    LayoutGrid,
    type LucideIcon,
    type LucideProps,
    Mail,
    NotebookPen,
    Palette,
    Plug,
    ScrollText,
    Settings,
    Shield,
    ToggleRight,
    Users,
} from 'lucide-react';

import { type NavIcon as Name } from '@/wayfinder/pages';

const icons: Record<Name, LucideIcon> = {
    activity: Activity,
    bot: Bot,
    briefcase: Briefcase,
    contact: Contact,
    history: History,
    'key-round': KeyRound,
    'layout-grid': LayoutGrid,
    mail: Mail,
    'notebook-pen': NotebookPen,
    palette: Palette,
    plug: Plug,
    'scroll-text': ScrollText,
    settings: Settings,
    shield: Shield,
    'toggle-right': ToggleRight,
    users: Users,
};

export function NavIcon({ name, ...props }: { name: Name } & LucideProps) {
    const Icon = icons[name];

    return <Icon {...props} />;
}
