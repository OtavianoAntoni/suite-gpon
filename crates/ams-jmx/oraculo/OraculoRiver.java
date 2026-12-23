import java.io.ByteArrayOutputStream;
import java.io.Externalizable;
import java.io.ObjectStreamClass;
import java.io.ObjectStreamField;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import javax.management.ObjectName;

import org.jboss.marshalling.Marshaller;
import org.jboss.marshalling.MarshallerFactory;
import org.jboss.marshalling.Marshalling;
import org.jboss.marshalling.MarshallingConfiguration;

import com.alcatel.axs.api.bidm.CustomerCriteria;
import com.alcatel.axs.api.bidm.CustomerCriteriaAttribute;
import com.alcatel.axs.api.bidm.CustomerOperator;
import com.alcatel.axs.management.MObjectType;

/**
 * Oráculo local: gera, com o river do próprio cliente AMS, os bytes que o Rust tem de reproduzir
 * para {@code SmaService.findCustomers}. NÃO abre conexão nenhuma.
 *
 * <pre>
 * javac -encoding UTF-8 -cp "AMS\plugins\...platform...\lib\*" -d SAIDA_CLASSES OraculoRiver.java
 * java  -cp "AMS\plugins\...platform...\lib\*;SAIDA_CLASSES" OraculoRiver PASTA_DE_SAIDA [MOID ...]
 * </pre>
 *
 * Grava findCustomers-molde.bin (só a lista de critérios), findCustomers-invoke.bin (o fluxo do
 * marshaller de um invoke completo) e queryFindCustomers-invoke.bin (caminho da GUI, coleção de
 * ids vazia), e imprime classe, SUID, campos e as constantes de CustomerOperator.
 *
 * Com um ou mais MOID (ex.: /elementNr=149) grava também moid-lista.bin (o AMS_MOLDE_IDS da sonda),
 * moid-lista.txt e queryFindCustomers-ids-invoke.bin.
 */
public class OraculoRiver {
    /** Igual a {@code busca::MARCADOR_SERIAL}. */
    private static final String MARCADOR = "AMSJMXMOLDESERIAL";

    public static void main(String[] args) throws Exception {
        if (args.length < 1) {
            System.out.println("uso: OraculoRiver <pasta-de-saida> [moid ...]");
            System.exit(2);
        }
        for (Class<?> c : new Class<?>[] {CustomerCriteria.class, CustomerCriteriaAttribute.class,
                MObjectType.class, CustomerOperator.class}) {
            descrever(c);
        }
        for (CustomerOperator o : CustomerOperator.values()) {
            System.out.println("    operador " + o.name());
        }
        for (String nome : new String[] {"com.alcatel.axs.management.naming.MObjectId",
                "com.alcatel.axs.management.naming.MObjectIdField"}) {
            try {
                descrever(Class.forName(nome));
            } catch (ClassNotFoundException e) {
                System.out.println(nome + " nao encontrada");
            }
        }

        /* Mesma construcao do PocAms.java, que ja devolveu resultado no AMS. */
        Map<MObjectType, List<CustomerCriteriaAttribute>> mapa =
                new HashMap<MObjectType, List<CustomerCriteriaAttribute>>();
        mapa.put(new MObjectType("nemodel.iSAM.6.2:service=ont,type=mobject"),
                Arrays.asList(new CustomerCriteriaAttribute("bponOntSerialNumber")));
        List<CustomerCriteria> criterios = new ArrayList<CustomerCriteria>();
        criterios.add(new CustomerCriteria(mapa, CustomerOperator.EQUAL, MARCADOR));

        MarshallerFactory fabrica = Marshalling.getProvidedMarshallerFactory("river");
        MarshallingConfiguration conf = new MarshallingConfiguration();
        conf.setVersion(2);

        ByteArrayOutputStream molde = new ByteArrayOutputStream();
        Marshaller m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(molde));
        m.writeObject(criterios);
        m.finish();

        byte[] invoke = invoke(fabrica, conf, "application.sma:service=SmaService",
                new Object[] {criterios}, new String[] {"java.util.List"});

        Files.write(Paths.get(args[0], "findCustomers-molde.bin"), molde.toByteArray());
        Files.write(Paths.get(args[0], "findCustomers-invoke.bin"), invoke);
        System.out.println("molde " + molde.size() + " bytes, invoke " + invoke.length + " bytes");

        /* Caminho da GUI: QueryService.findCustomers(List, Collection). */
        String gui = "application.queries:service=queryService,type=vaddapp";
        String[] assinaturaGui = {"java.util.List", "java.util.Collection"};
        Files.write(Paths.get(args[0], "queryFindCustomers-invoke.bin"), invoke(fabrica, conf, gui,
                new Object[] {criterios, new ArrayList<Object>()}, assinaturaGui));

        if (args.length == 1) {
            return;
        }
        List<Object> ids = new ArrayList<Object>();
        List<String> textos = new ArrayList<String>();
        for (int i = 1; i < args.length; i++) {
            Object id = novoMoid(args[i]);
            System.out.println("moid " + args[i] + " -> " + id);
            ids.add(id);
            textos.add(args[i]);
        }
        ByteArrayOutputStream lista = new ByteArrayOutputStream();
        m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(lista));
        m.writeObject(ids);
        m.finish();
        Files.write(Paths.get(args[0], "moid-lista.bin"), lista.toByteArray());
        Files.write(Paths.get(args[0], "moid-lista.txt"), textos, StandardCharsets.UTF_8);
        Files.write(Paths.get(args[0], "queryFindCustomers-ids-invoke.bin"),
                invoke(fabrica, conf, gui, new Object[] {criterios, ids}, assinaturaGui));
    }

    /** Mesma sequencia do ClientConnection.invoke do remoting-jmx v2. */
    private static byte[] invoke(MarshallerFactory fabrica, MarshallingConfiguration conf,
            String objeto, Object[] argumentos, String[] assinatura) throws Exception {
        ByteArrayOutputStream saida = new ByteArrayOutputStream();
        Marshaller m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(saida));
        m.writeObject(new ObjectName(objeto));
        m.writeByte(0x08);
        m.writeUTF("findCustomers");
        m.writeByte(0x05);
        m.writeInt(argumentos.length);
        for (Object argumento : argumentos) {
            m.writeObject(argumento);
        }
        m.writeByte(0x09);
        m.writeInt(assinatura.length);
        for (String tipo : assinatura) {
            m.writeUTF(tipo);
        }
        m.finish();
        return saida.toByteArray();
    }

    /**
     * O construtor de MObjectId nao foi medido: procura por reflexao um construtor ou fabrica
     * publica que receba String e, se nao houver, lista o que existe.
     */
    private static Object novoMoid(String texto) throws Exception {
        Class<?> c = Class.forName("com.alcatel.axs.management.naming.MObjectId");
        Class<?>[] umTexto = {String.class};
        for (Constructor<?> k : c.getConstructors()) {
            if (Arrays.equals(k.getParameterTypes(), umTexto)) {
                return k.newInstance(texto);
            }
        }
        for (Method f : c.getMethods()) {
            if (Modifier.isStatic(f.getModifiers()) && f.getReturnType() == c
                    && Arrays.equals(f.getParameterTypes(), umTexto)) {
                return f.invoke(null, texto);
            }
        }
        for (Constructor<?> k : c.getConstructors()) {
            System.out.println("  construtor: " + k);
        }
        for (Method f : c.getMethods()) {
            if (Modifier.isStatic(f.getModifiers())) {
                System.out.println("  estatico: " + f);
            }
        }
        throw new IllegalStateException("MObjectId sem construtor/fabrica de String (lista acima)");
    }

    private static void descrever(Class<?> c) {
        ObjectStreamClass d = ObjectStreamClass.lookup(c);
        if (d == null) {
            System.out.println(c.getName() + " NAO serializavel");
            return;
        }
        System.out.println(c.getName() + " suid=" + d.getSerialVersionUID() + " enum=" + c.isEnum()
                + " externalizable=" + Externalizable.class.isAssignableFrom(c));
        for (ObjectStreamField f : d.getFields()) {
            System.out.println("    " + f.getType().getName() + " " + f.getName());
        }
    }
}
