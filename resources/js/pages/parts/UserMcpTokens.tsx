import PackageUi from '@/components/package-ui';
import { FormSection } from '@/components/form-section';
import TextLink from '@/components/text-link';
import { useTranslation } from '@/lib/i18n';
import { McpTokenList } from '@/vendor/mcp-access/components/McpTokens';
import { type PageProps } from '@/wayfinder/pages';

// An account's MCP tokens, in a build with MCP: loaded on its own, with the packages' tables, only on the page of an
// existing account.
export default function UserMcpTokens({ mcp_tokens }: PageProps<'users/Form'>) {
    const { t } = useTranslation();

    if (!mcp_tokens) {
        return null;
    }

    return (
        <FormSection
            title={t('MCP access')}
            description={t('This account’s personal tokens for MCP clients. Revoking one ends its access right away.')}
        >
            <PackageUi>
                <McpTokenList tokens={mcp_tokens.tokens} />
            </PackageUi>
            {mcp_tokens.log && (
                <TextLink href={mcp_tokens.log} className="w-fit text-sm">
                    {t('What this account’s tokens changed')}
                </TextLink>
            )}
        </FormSection>
    );
}
