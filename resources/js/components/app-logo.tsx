import { AppLogoIcon } from '@/components/app-logo-icon';
import { usePage } from '@inertiajs/react';

export function AppLogo({ title }: { title?: string }) {
    const { name } = usePage().props;

    return (
        <>
            <div className="flex aspect-square size-8 items-center justify-center">
                <AppLogoIcon className="size-6 object-contain" />
            </div>
            <div className="ml-1 grid flex-1 text-left text-sm">
                <span className="mb-0.5 truncate leading-tight font-semibold">{title ?? name}</span>
            </div>
        </>
    );
}
