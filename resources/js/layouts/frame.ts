import AppLayout from '@/layouts/app-layout';
import FeedbackLayout from '@/layouts/feedback-layout';
import { type ComponentType, type ReactNode } from 'react';

type Frame = 'bare' | 'guest' | 'package' | 'app';

const pagesWithoutAppLayout = ['Error'];
// The authentication package's pages for someone not signed in yet, framed by the package itself.
const guestPages = [
    'Login',
    'Register',
    'RegisterSocial',
    'ConfirmRegistration',
    'ForgotPassword',
    'ResetPassword',
    'MagicLink',
    'TwoFactorChallenge',
    'NewRecoveryCode',
].map((page) => `vendor/authentication/${page}`);
// The consent page of an agent's sign-in and its error page: one decision, without the application around it.
const consentPages = ['vendor/oauth/authorize/Show', 'vendor/oauth/authorize/Error'];

export function frameOf(page: string): Frame {
    if (pagesWithoutAppLayout.includes(page)) {
        return 'bare';
    }
    if (guestPages.includes(page) || consentPages.includes(page)) {
        return 'guest';
    }

    return page.startsWith('vendor/') ? 'package' : 'app';
}

/**
 * The layouts around `page`, outermost first. The packages' table loads with the first page that has it, so the pages
 * without it leave it out of their download.
 */
export async function layoutsOf(page: string): Promise<ComponentType<{ children: ReactNode }>[]> {
    switch (frameOf(page)) {
        case 'bare':
            return [FeedbackLayout];
        case 'guest':
            return [FeedbackLayout, (await import('@/layouts/package-layout')).default];
        case 'package':
            return [FeedbackLayout, AppLayout, (await import('@/layouts/package-layout')).default];
        case 'app':
            return [FeedbackLayout, AppLayout];
    }
}
