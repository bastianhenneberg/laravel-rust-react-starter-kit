import { usePage } from '@inertiajs/react';
import { cn } from 'cn';
import { type ImgHTMLAttributes } from 'react';

type AppLogoIconProps = Omit<ImgHTMLAttributes<HTMLImageElement>, 'src' | 'alt'>;

// The app's own pictures: an app brings its logo as these two files, the light one and the one for dark mode.
// Chosen by Tailwind's `dark:` rather than in JavaScript, so the right logo is in the first paint...
export function AppLogoIcon({ className, ...props }: AppLogoIconProps) {
    const { name } = usePage().props;

    return (
        <>
            <img src="/images/logo-dark.svg" alt={name} className={cn('hidden dark:block', className)} {...props} />
            <img src="/images/logo.svg" alt={name} className={cn('block dark:hidden', className)} {...props} />
        </>
    );
}
