import PackageUi from '@/components/package-ui';
import { McpActionsSection } from '@/vendor/mcp-access/components/McpActions';
import { McpTokensSection } from '@/vendor/mcp-access/components/McpTokens';
import { type PageProps } from '@/wayfinder/pages';

// The profile's MCP tokens, for who may use MCP in a build with it: loaded on its own, as the packages' tables would
// otherwise weigh on every profile.
export default function ProfileMcp({ mcp }: PageProps<'profile/Edit'>) {
    if (!mcp) {
        return null;
    }

    return (
        <PackageUi>
            <McpTokensSection mcp={mcp} />
            <McpActionsSection actions={mcp.actions} />
        </PackageUi>
    );
}
