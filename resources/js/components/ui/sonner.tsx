'use client';

import { usePage } from '@inertiajs/react';
import { CircleCheckIcon, InfoIcon, Loader2Icon, OctagonXIcon, TriangleAlertIcon } from 'lucide-react';
import * as React from 'react';
import { Toaster as Sonner, type ToasterProps } from 'sonner';

// shadcn takes the colour scheme from next-themes; here it is the user's own appearance setting...
const Toaster = ({ ...props }: ToasterProps) => {
    const { auth, dir } = usePage().props;

    return (
        <Sonner
            theme={auth.user?.appearance ?? 'system'}
            dir={dir}
            className="toaster group"
            icons={{
                success: <CircleCheckIcon className="size-4" />,
                info: <InfoIcon className="size-4" />,
                warning: <TriangleAlertIcon className="size-4" />,
                error: <OctagonXIcon className="size-4" />,
                loading: <Loader2Icon className="size-4 animate-spin" />,
            }}
            style={
                {
                    '--normal-bg': 'var(--popover)',
                    '--normal-text': 'var(--popover-foreground)',
                    '--normal-border': 'var(--border)',
                    '--border-radius': 'var(--radius)',
                    fontFamily: 'var(--font-sans)',
                } as React.CSSProperties
            }
            {...props}
        />
    );
};

export { Toaster };
