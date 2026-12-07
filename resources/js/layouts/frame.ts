type Frame = 'bare' | 'guest' | 'package' | 'app';

const pagesWithoutAppLayout = ['Error'];
// The authentication package's pages for someone not signed in yet, framed by the package itself...
const guestPages = [
    'Login',
    'Register',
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
