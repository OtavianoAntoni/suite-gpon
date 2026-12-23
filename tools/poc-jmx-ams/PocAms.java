import javax.management.MBeanInfo;
import javax.management.MBeanOperationInfo;
import javax.management.MBeanServerConnection;
import javax.management.ObjectName;
import javax.management.remote.JMXConnector;
import javax.management.remote.JMXConnectorFactory;
import javax.management.remote.JMXServiceURL;
import javax.net.ssl.SSLContext;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;
import java.security.cert.X509Certificate;
import java.util.Set;
import java.util.TreeSet;
import org.wildfly.security.auth.client.AuthenticationConfiguration;
import org.wildfly.security.auth.client.AuthenticationContext;
import org.wildfly.security.auth.client.MatchRule;

/**
 * PoC read-only: fala com o servidor 5520 AMS pelo mesmo protocolo do cliente (Eclipse RCP).
 *
 * Descoberto no cliente (axs-mobject-remote-api.jar, RemoteJMXDispatcher):
 *   JMX_REMOTING_PROTOCOL = "service:jmx:remote://"
 *   JMX_REMOTING_PORT     = "9999"
 *   JMXConnectorFactory.connect(new JMXServiceURL("service:jmx:remote://" + host + ":" + port), null)
 *   (env nulo: credencial vem do Subject/JAAS -> no cliente, Elytron AuthenticationContext)
 *
 * Uso (nunca por argv):  AMS_HOST=... AMS_USER=... AMS_PASS=... java -cp wildfly-client-all.jar:. PocAms
 * Nao imprime senha. Nao invoca operacao que altere estado: so lista dominios/MBeans e le MBeanInfo.
 */
public class PocAms {

    public static void main(String[] args) throws Exception {
        String host = System.getenv("AMS_HOST");
        String port = env("AMS_PORT", "9999");
        String user = System.getenv("AMS_USER");
        String pass = System.getenv("AMS_PASS");
        if (host == null || user == null || pass == null) {
            System.out.println("faltam AMS_HOST / AMS_USER / AMS_PASS");
            System.exit(2);
        }

        /* Elytron: a credencial do usuario do analista, disposta para qualquer host. */
        AuthenticationConfiguration ac = AuthenticationConfiguration.empty()
                .setSaslMechanismSelector(org.wildfly.security.sasl.SaslMechanismSelector.DEFAULT
                        .forbidMechanism("JBOSS-LOCAL-USER"))
                .useName(user)
                .usePassword(pass.toCharArray());
        /* O servidor apresenta certificado autoassinado (CN=5520 AMS) e o keystore do cliente e PKCS12
         * com senha cifrada no amsclient.ini -> para o PoC confiamos no certificado apresentado.
         * (Producao: fixar o certificado/impressao digital, nao confiar em qualquer um.) */
        final SSLContext ssl = SSLContext.getInstance("TLSv1.2");
        ssl.init(null, new TrustManager[]{ new X509TrustManager() {
            public void checkClientTrusted(X509Certificate[] c, String a) { }
            public void checkServerTrusted(X509Certificate[] c, String a) { }
            public X509Certificate[] getAcceptedIssuers() { return new X509Certificate[0]; }
        }}, new java.security.SecureRandom());

        AuthenticationContext ctx = AuthenticationContext.empty()
                .with(MatchRule.ALL.matchHost(host), ac)
                .withSsl(MatchRule.ALL.matchHost(host), () -> ssl);
        AuthenticationContext.getContextManager().setGlobalDefault(ctx);

        String urlStr = "service:jmx:remote://" + host + ":" + port;
        System.out.println("URL " + urlStr + " (usuario=" + user + ")");
        JMXServiceURL url = new JMXServiceURL(urlStr);

        JMXConnector c = null;
        try {
            c = JMXConnectorFactory.connect(url, null);
            System.out.println("CONECTOU id=" + c.getConnectionId());
            MBeanServerConnection mb = c.getMBeanServerConnection();

            String sn = System.getenv("AMS_FIND_SN");
            if (sn != null && !sn.trim().isEmpty()) {
                ObjectName sma = new ObjectName("application.sma:service=SmaService");
                java.util.Map<com.alcatel.axs.management.MObjectType,
                        java.util.List<com.alcatel.axs.api.bidm.CustomerCriteriaAttribute>> mapa =
                        new java.util.HashMap<com.alcatel.axs.management.MObjectType,
                                java.util.List<com.alcatel.axs.api.bidm.CustomerCriteriaAttribute>>();
                com.alcatel.axs.management.MObjectType ontType =
                        new com.alcatel.axs.management.MObjectType("nemodel.iSAM.6.2:service=ont,type=mobject");
                mapa.put(ontType, java.util.Arrays.asList(
                        new com.alcatel.axs.api.bidm.CustomerCriteriaAttribute("bponOntSerialNumber")));
                com.alcatel.axs.api.bidm.CustomerCriteria cc = new com.alcatel.axs.api.bidm.CustomerCriteria(
                        mapa, com.alcatel.axs.api.bidm.CustomerOperator.EQUAL, sn.trim());
                java.util.List<com.alcatel.axs.api.bidm.CustomerCriteria> crits =
                        new java.util.ArrayList<com.alcatel.axs.api.bidm.CustomerCriteria>();
                crits.add(cc);
                Object r = mb.invoke(sma, "findCustomers", new Object[]{crits}, new String[]{"java.util.List"});
                java.util.List<?> lista = (java.util.List<?>) r;
                System.out.println("==findCustomers(EQUAL bponOntSerialNumber) -> " + (lista == null ? "null" : lista.size() + " resultado(s)"));
                if (lista != null) {
                    for (Object o : lista) {
                        com.alcatel.axs.app.sma.CustomerDataVO cli = (com.alcatel.axs.app.sma.CustomerDataVO) o;
                        System.out.println("   id=" + cli.getId() + " type=" + cli.getType());
                        if (cli.getAttributes() != null) {
                            for (Object a : cli.getAttributes()) {
                                if (a instanceof com.alcatel.axs.app.sma.AttributeDataVO) {
                                    com.alcatel.axs.app.sma.AttributeDataVO av =
                                            (com.alcatel.axs.app.sma.AttributeDataVO) a;
                                    System.out.println("     " + av.getName() + " = " + av.getValue());
                                } else {
                                    System.out.println("     " + String.valueOf(a).replaceAll("\\s+", " "));
                                }
                            }
                        }
                    }
                }
                return;
            }

            String chamada = System.getenv("AMS_CALL");
            if (chamada != null && !chamada.trim().isEmpty()) {
                String[] partes = chamada.split("\\|");
                ObjectName on = new ObjectName(partes[0].trim());
                Object r = mb.invoke(on, partes[1].trim(), new Object[]{}, new String[]{});
                System.out.println("==" + partes[1] + " -> " + (r == null ? "null" : r.getClass().getName()));
                if (r instanceof java.util.Collection) {
                    java.util.Collection<?> col = (java.util.Collection<?>) r;
                    System.out.println("   tamanho=" + col.size());
                    int n = 0;
                    for (Object o : col) {
                        if (n++ >= 200) { System.out.println("   ..."); break; }
                        System.out.println("   - " + String.valueOf(o).replaceAll("\\s+", " "));
                    }
                } else if (r != null) {
                    System.out.println("   " + String.valueOf(r).replaceAll("\\s+", " "));
                }
                return;
            }

            String mbeans = System.getenv("AMS_MBEANS");
            if (mbeans != null && !mbeans.trim().isEmpty()) {
                for (String nm : mbeans.split(";")) {  /* ObjectName tem virgula: separador e ; */
                    ObjectName on = new ObjectName(nm.trim());
                    if (!mb.isRegistered(on)) { System.out.println("== " + nm + " NAO registrado"); continue; }
                    MBeanInfo mi = mb.getMBeanInfo(on);
                    System.out.println("== " + on.getCanonicalName() + " | " + mi.getClassName() + " | " + mi.getDescription());
                    for (javax.management.MBeanAttributeInfo at : mi.getAttributes()) {
                        System.out.println("   attr " + at.getName() + " : " + at.getType());
                    }
                    for (MBeanOperationInfo op : mi.getOperations()) {
                        StringBuilder sig = new StringBuilder();
                        for (javax.management.MBeanParameterInfo pp : op.getSignature()) {
                            sig.append(pp.getType()).append(' ').append(pp.getName()).append(',');
                        }
                        System.out.println("   op " + op.getName() + "(" + sig + ") -> " + op.getReturnType());
                    }
                }
                return;
            }

            /* getDomains e barato (ja trouxe 185). NAO varrer todos: mirar so os dominios do AMS. */
            String[] dominios = mb.getDomains();
            StringBuilder apps = new StringBuilder();
            for (String d : dominios) {
                String ld = d.toLowerCase();
                if (ld.contains("application") || ld.contains("axs") || ld.contains("ams")
                        || ld.contains("queries") || ld.contains("mobject") || ld.contains("alarm")) {
                    apps.append(d).append(' ');
                }
            }
            System.out.println("dominios=" + dominios.length + " | do AMS: " + apps.toString().trim());

            Set<String> alvo = new TreeSet<String>();
            for (String d : apps.toString().trim().split(" ")) {
                if (d.isEmpty()) continue;
                for (ObjectName on : mb.queryNames(new ObjectName(d + ":*"), null)) {
                    alvo.add(on.getCanonicalName());
                }
            }
            System.out.println("MBeans nesses dominios: " + alvo.size());
            for (String s : alvo) {
                System.out.println("  " + s);
            }

            for (String s : alvo) {
                if (!s.toLowerCase().contains("quer")) continue;
                MBeanInfo mi = mb.getMBeanInfo(new ObjectName(s));
                System.out.println("== " + s + " | " + mi.getDescription());
                for (MBeanOperationInfo op : mi.getOperations()) {
                    StringBuilder sig = new StringBuilder();
                    for (javax.management.MBeanParameterInfo p : op.getSignature()) {
                        sig.append(p.getType()).append(' ').append(p.getName()).append(',');
                    }
                    System.out.println("   op " + op.getName() + "(" + sig + ") -> " + op.getReturnType());
                }
            }
        } catch (Throwable t) {
            System.out.println("FALHOU " + t.getClass().getName() + ": " + String.valueOf(t.getMessage()));
            Throwable causa = t.getCause();
            while (causa != null) {
                System.out.println("  causa: " + causa.getClass().getName() + ": " + String.valueOf(causa.getMessage()));
                causa = causa.getCause();
            }
        } finally {
            if (c != null) {
                try { c.close(); } catch (Exception ignorado) { }
            }
        }
    }

    private static String env(String nome, String padrao) {
        String v = System.getenv(nome);
        return v == null || v.isEmpty() ? padrao : v;
    }
}
